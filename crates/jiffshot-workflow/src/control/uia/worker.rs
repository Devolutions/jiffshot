//! Pooled COM/MTA worker threads, UI Automation context setup, and level-order
//! tree walking.

use super::{editable, leaf, root_window, short, Node, GRACE, MAX_NODES};
use crate::control::journal;
use crate::control::matching::contains_ascii_icase;
use crate::control::{internal, not_found};
use jiffshot_capture::Rect;
use jiffshot_control::{Error, ErrorCode};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::BSTR;
use windows::Win32::Foundation::HWND as WinHwnd;
use windows::Win32::System::Com::{
    CoCreateInstance, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;

const MAX_IDLE_WORKERS: usize = 4;
const FIND_RETRIES: usize = 3;
const FIND_RETRY_DELAY: Duration = Duration::from_millis(100);
const MAX_PATH_DEPTH: usize = 25;
const MAX_DEEP_CHILDREN: usize = 500;

thread_local! {
    /// Whether a failed property search is retried on the spot. Waits poll
    /// anyway, so they disable inline retries to avoid delaying the next poll.
    static RETRY_SEARCHES: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// How much UI Automation data a walk or property search fetches per element.
#[derive(Clone, Copy)]
pub(super) enum Detail {
    /// All properties and patterns (for `elements`, `select`, matched nodes).
    Full,
    /// Core identification and geometry properties only (fast search walks).
    Slim,
    /// Core properties plus `LabeledBy` (fast `--labeled-by` walks).
    SlimWithLabel,
}

/// UI Automation objects owned by one MTA worker thread.
pub struct Ctx {
    pub automation: IUIAutomation,
    pub(super) walker: IUIAutomationTreeWalker,
    pub(super) request: IUIAutomationCacheRequest,
    search_request: IUIAutomationCacheRequest,
    search_label_request: IUIAutomationCacheRequest,
    all: IUIAutomationCondition,
}

impl Ctx {
    fn new() -> Result<Ctx, Error> {
        let e = |e: windows::core::Error| internal(format!("UI Automation is unavailable: {e}"));
        // SAFETY: COM was initialized on this thread by `ComGuard::enter_mta`.
        unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(e)?;
            let walker = automation.RawViewWalker().map_err(e)?;
            let all = automation.CreateTrueCondition().map_err(e)?;
            const SLIM_PROPS: &[UIA_PROPERTY_ID] = &[
                UIA_NamePropertyId,
                UIA_LocalizedControlTypePropertyId,
                UIA_ControlTypePropertyId,
                UIA_AutomationIdPropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_NativeWindowHandlePropertyId,
            ];
            let make_slim = |with_labeled_by: bool| -> Result<IUIAutomationCacheRequest, Error> {
                let req = automation.CreateCacheRequest().map_err(e)?;
                for &property in SLIM_PROPS {
                    req.AddProperty(property).map_err(e)?;
                }
                if with_labeled_by {
                    req.AddProperty(UIA_LabeledByPropertyId).map_err(e)?;
                }
                req.SetTreeFilter(&all).map_err(e)?;
                Ok(req)
            };
            let request = make_slim(false)?;
            for property in [
                UIA_ClassNamePropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_ValueValuePropertyId,
                UIA_ValueIsReadOnlyPropertyId,
                UIA_ToggleToggleStatePropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
                UIA_ExpandCollapseExpandCollapseStatePropertyId,
                UIA_LegacyIAccessibleDefaultActionPropertyId,
            ] {
                request.AddProperty(property).map_err(e)?;
            }
            for pattern in [
                UIA_InvokePatternId,
                UIA_ValuePatternId,
                UIA_TogglePatternId,
                UIA_SelectionItemPatternId,
                UIA_ExpandCollapsePatternId,
                UIA_LegacyIAccessiblePatternId,
            ] {
                request.AddPattern(pattern).map_err(e)?;
            }
            let search_request = make_slim(false)?;
            let search_label_request = make_slim(true)?;
            Ok(Ctx {
                automation,
                walker,
                request,
                search_request,
                search_label_request,
                all,
            })
        }
    }

    pub(super) fn cache_request(&self, detail: Detail) -> &IUIAutomationCacheRequest {
        match detail {
            Detail::Full => &self.request,
            Detail::Slim => &self.search_request,
            Detail::SlimWithLabel => &self.search_label_request,
        }
    }

    pub(super) fn read_node(
        &self,
        e: &IUIAutomationElement,
        detail: Detail,
        depth: usize,
        path: &str,
        window: isize,
    ) -> Node {
        match detail {
            Detail::Full => self.node(e, depth, path, window),
            Detail::Slim | Detail::SlimWithLabel => self.slim_node(e, depth, window),
        }
    }

    pub(super) fn root(&self, hwnd: isize) -> Result<IUIAutomationElement, Error> {
        // SAFETY: COM call on an object we hold.
        unsafe {
            self.automation
                .ElementFromHandle(WinHwnd(hwnd as *mut _))
                .and_then(|e| e.BuildUpdatedCache(&self.request))
                .map_err(|e| internal(format!("UI Automation cannot read window {hwnd:#x}: {e}")))
        }
    }

    /// Full node for an element read with `Detail::Full`.
    pub(super) fn node(
        &self,
        e: &IUIAutomationElement,
        depth: usize,
        path: &str,
        window: isize,
    ) -> Node {
        // SAFETY: cached property reads on a live element.
        unsafe {
            let text =
                |r: windows::core::Result<BSTR>| r.map(|s| s.to_string()).unwrap_or_default();
            let flag = |r: windows::core::Result<windows::core::BOOL>| {
                r.map(|b| b.as_bool()).unwrap_or(false)
            };
            let rect = e
                .CachedBoundingRectangle()
                .map(|r| Rect::from_ltrb(r.left, r.top, r.right, r.bottom))
                .unwrap_or_default();
            let automation_id = text(e.CachedAutomationId());
            let class_name = text(e.CachedClassName());
            // Some toolkits omit `IsPassword` on custom password editors:
            // treat a class name or automation id naming a password the same way.
            let password = flag(e.CachedIsPassword())
                || contains_ascii_icase(&class_name, "password")
                || contains_ascii_icase(&automation_id, "password");
            let mut patterns = Vec::new();
            if e.GetCachedPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .is_ok()
            {
                patterns.push("invoke");
            }
            let (mut value, mut read_only) = (None, None);
            if let Ok(p) = e.GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
                patterns.push("value");
                read_only = Some(flag(p.CachedIsReadOnly()));
                if !password {
                    value = p.CachedValue().ok().map(|v| short(&v.to_string(), 256));
                }
            }
            let toggle_state = e
                .GetCachedPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .ok()
                .map(|p| {
                    patterns.push("toggle");
                    match p.CachedToggleState() {
                        Ok(s) if s == ToggleState_On => "on",
                        Ok(s) if s == ToggleState_Off => "off",
                        _ => "indeterminate",
                    }
                });
            let selected = e
                .GetCachedPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                .ok()
                .map(|p| {
                    patterns.push("select");
                    flag(p.CachedIsSelected())
                });
            let expand_state = e
                .GetCachedPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                )
                .ok()
                .map(|p| {
                    patterns.push("expand");
                    match p.CachedExpandCollapseState() {
                        Ok(s) if s == ExpandCollapseState_Expanded => "expanded",
                        Ok(s) if s == ExpandCollapseState_Collapsed => "collapsed",
                        Ok(s) if s == ExpandCollapseState_PartiallyExpanded => "partial",
                        _ => "leaf",
                    }
                });
            let default_action = e
                .GetCachedPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                    UIA_LegacyIAccessiblePatternId,
                )
                .ok()
                .and_then(|p| {
                    patterns.push("legacy");
                    p.CachedDefaultAction().ok().map(|s| s.to_string())
                })
                .filter(|s| !s.is_empty());
            let native = e
                .CachedNativeWindowHandle()
                .map(|h| h.0 as isize)
                .unwrap_or(0);
            Node {
                name: text(e.CachedName()),
                control_type: text(e.CachedLocalizedControlType()),
                automation_id,
                class_name,
                center: (rect.x + rect.width / 2, rect.y + rect.height / 2),
                rect,
                enabled: e.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(true),
                focused: flag(e.CachedHasKeyboardFocus()),
                offscreen: flag(e.CachedIsOffscreen()),
                selected,
                toggle_state,
                expand_state,
                value,
                read_only,
                password,
                patterns,
                default_action,
                window: if native != 0 && native != window {
                    root_window(native)
                } else {
                    window
                },
                path: path.to_string(),
                depth,
                type_id: e.CachedControlType().map(|t| t.0).unwrap_or(0),
            }
        }
    }

    /// Lightweight node built from `Detail::Slim` / `Detail::SlimWithLabel`
    /// without querying patterns, values, or MSAA LegacyIAccessible.
    pub(super) fn slim_node(&self, e: &IUIAutomationElement, depth: usize, window: isize) -> Node {
        // SAFETY: cached property reads on a live element.
        unsafe {
            let text =
                |r: windows::core::Result<BSTR>| r.map(|s| s.to_string()).unwrap_or_default();
            let flag = |r: windows::core::Result<windows::core::BOOL>| {
                r.map(|b| b.as_bool()).unwrap_or(false)
            };
            let rect = e
                .CachedBoundingRectangle()
                .map(|r| Rect::from_ltrb(r.left, r.top, r.right, r.bottom))
                .unwrap_or_default();
            let native = e
                .CachedNativeWindowHandle()
                .map(|h| h.0 as isize)
                .unwrap_or(0);
            Node {
                name: text(e.CachedName()),
                control_type: text(e.CachedLocalizedControlType()),
                automation_id: text(e.CachedAutomationId()),
                class_name: String::new(),
                center: (rect.x + rect.width / 2, rect.y + rect.height / 2),
                rect,
                enabled: e.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(true),
                focused: false,
                offscreen: flag(e.CachedIsOffscreen()),
                selected: None,
                toggle_state: None,
                expand_state: None,
                value: None,
                read_only: None,
                password: false,
                patterns: Vec::new(),
                default_action: None,
                window: if native != 0 && native != window {
                    root_window(native)
                } else {
                    window
                },
                path: String::new(),
                depth,
                type_id: e.CachedControlType().map(|t| t.0).unwrap_or(0),
            }
        }
    }

    /// Populates full properties/patterns (and optionally path) for a matched
    /// element previously read with a slim cache request.
    pub(super) fn upgrade(
        &self,
        e: &IUIAutomationElement,
        fallback: Node,
        window: isize,
        root: Option<&IUIAutomationElement>,
    ) -> Node {
        // SAFETY: COM call on a live element.
        let mut node = match unsafe { e.BuildUpdatedCache(&self.request) } {
            Ok(fresh) => self.node(&fresh, fallback.depth, &fallback.path, window),
            Err(_) => fallback,
        };
        if let Some(root) = root {
            node.path = self.path_of(e, root);
        }
        node
    }

    pub(super) fn children_with(
        &self,
        parent: &IUIAutomationElement,
        request: &IUIAutomationCacheRequest,
    ) -> Vec<IUIAutomationElement> {
        // SAFETY: COM calls on objects we hold.
        unsafe {
            let Ok(found) = parent.FindAllBuildCache(TreeScope_Children, &self.all, request) else {
                return Vec::new();
            };
            let n = found.Length().unwrap_or(0).max(0);
            (0..n).filter_map(|i| found.GetElement(i).ok()).collect()
        }
    }

    /// Descendants of `parent` down to `depth` levels, nearest first.
    pub(super) fn children_deep(
        &self,
        parent: &IUIAutomationElement,
        depth: usize,
    ) -> Vec<IUIAutomationElement> {
        let mut out = Vec::new();
        let mut level = vec![parent.clone()];
        for _ in 0..depth {
            let next: Vec<_> = level
                .iter()
                .flat_map(|p| self.children_with(p, &self.search_request))
                .collect();
            if next.is_empty() || out.len() + next.len() > MAX_DEEP_CHILDREN {
                out.extend(next);
                break;
            }
            out.extend(next.iter().cloned());
            level = next;
        }
        out
    }

    /// First enabled editable descendant of `parent` within `depth` levels.
    pub(super) fn first_editable_child(
        &self,
        parent: &IUIAutomationElement,
        depth: usize,
    ) -> Option<IUIAutomationElement> {
        self.children_deep(parent, depth).into_iter().find(|c| {
            // SAFETY: cached reads on elements fetched with `search_request`.
            unsafe {
                let t = c.CachedControlType().map(|t| t.0).unwrap_or(0);
                editable(t) && c.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(false)
            }
        })
    }

    /// Descendants of `scope` matching a string property condition, in one call.
    pub(super) fn find_by_with(
        &self,
        scope: &IUIAutomationElement,
        property: UIA_PROPERTY_ID,
        value: &str,
        request: &IUIAutomationCacheRequest,
    ) -> Result<Vec<IUIAutomationElement>, Error> {
        let variant = VARIANT::from(value);
        // SAFETY: COM calls; `variant` owns its BSTR and frees it on drop.
        unsafe {
            let condition = self
                .automation
                .CreatePropertyConditionEx(property, &variant, PropertyConditionFlags_IgnoreCase)
                .map_err(|e| internal(format!("UI Automation condition: {e}")))?;
            // Apps that dynamically rebuild part of their tree (such as filtered
            // lists) occasionally return transient E_FAIL during traversal.
            let mut attempt = 0;
            let found = loop {
                match scope.FindAllBuildCache(TreeScope_Descendants, &condition, request) {
                    Ok(found) => break found,
                    Err(_) if attempt < FIND_RETRIES && RETRY_SEARCHES.with(|r| r.get()) => {
                        attempt += 1;
                        std::thread::sleep(FIND_RETRY_DELAY);
                    }
                    Err(e) => {
                        return Err(internal(format!("UI Automation search failed: {e}")));
                    }
                }
            };
            let n = found.Length().unwrap_or(0).max(0);
            Ok((0..n).filter_map(|i| found.GetElement(i).ok()).collect())
        }
    }

    pub(super) fn find_by(
        &self,
        scope: &IUIAutomationElement,
        property: UIA_PROPERTY_ID,
        value: &str,
    ) -> Result<Vec<IUIAutomationElement>, Error> {
        self.find_by_with(scope, property, value, &self.request)
    }

    /// The ancestors of `e` below `root`, formatted as `parent > child`.
    pub(super) fn path_of(&self, e: &IUIAutomationElement, root: &IUIAutomationElement) -> String {
        // SAFETY: COM calls on objects we hold.
        unsafe {
            let mut labels = Vec::new();
            let mut current = self.walker.GetParentElement(e).ok();
            while let Some(parent) = current {
                if labels.len() >= MAX_PATH_DEPTH
                    || self
                        .automation
                        .CompareElements(&parent, root)
                        .map(|b| b.as_bool())
                        .unwrap_or(true)
                {
                    break;
                }
                let Ok(cached) = parent.BuildUpdatedCache(&self.search_request) else {
                    break;
                };
                labels.push(self.slim_node(&cached, 0, 0).label());
                current = self.walker.GetParentElement(&parent).ok();
            }
            labels.reverse();
            labels.join(" > ")
        }
    }

    pub(super) fn focused_node(&self) -> Result<Node, Error> {
        // SAFETY: COM calls on objects we hold.
        unsafe {
            let e = self
                .automation
                .GetFocusedElementBuildCache(&self.request)
                .map_err(|e| not_found(format!("no control has keyboard focus: {e}")))?;
            let foreground =
                windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as isize;
            let mut node = self.node(&e, 0, "", foreground);
            if let Ok(root) = self.root(node.window) {
                node.path = self.path_of(&e, &root);
            }
            Ok(node)
        }
    }
}

// Worker pool ----------------------------------------------------------------

/// Retains one process-wide MTA usage cookie so COM proxy-stub DLLs are never
/// unloaded when a worker thread calls `CoUninitialize`.
pub fn ensure_mta_usage() {
    static RETAINED: std::sync::Once = std::sync::Once::new();
    RETAINED.call_once(|| {
        // SAFETY: process-lifetime MTA usage token.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

/// Paired `CoInitializeEx` / `CoUninitialize` guard for a worker thread.
pub struct ComGuard {
    uninit: bool,
}

impl ComGuard {
    pub fn enter_mta() -> Self {
        ensure_mta_usage();
        // SAFETY: balanced with `CoUninitialize` in `Drop` when initialization succeeds.
        let ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        ComGuard { uninit: ok }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninit {
            // SAFETY: paired with the successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

type WorkerJob = Box<dyn FnOnce(&Ctx) + Send + 'static>;

pub(super) struct WorkerRequest {
    pub op: Option<journal::Active>,
    pub retry_searches: bool,
    pub job: WorkerJob,
}

pub(super) struct Worker {
    tx: mpsc::SyncSender<WorkerRequest>,
}

static IDLE_WORKERS: Mutex<Vec<Worker>> = Mutex::new(Vec::new());

fn spawn_pooled_worker() -> Result<Worker, Error> {
    let (tx, rx) = mpsc::sync_channel::<WorkerRequest>(0);
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), Error>>(1);
    std::thread::Builder::new()
        .name("jiffshot-uia".into())
        .spawn(move || {
            let _com = ComGuard::enter_mta();
            let ctx = match Ctx::new() {
                Ok(ctx) => {
                    let _ = ready_tx.send(Ok(()));
                    ctx
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            while let Ok(req) = rx.recv() {
                journal::enter(req.op);
                RETRY_SEARCHES.with(|r| r.set(req.retry_searches));
                (req.job)(&ctx);
                journal::enter(None);
            }
            // Drop COM interfaces strictly before `_com` calls `CoUninitialize`.
            drop(ctx);
        })
        .map_err(internal)?;
    ready_rx
        .recv()
        .unwrap_or_else(|_| Err(internal("UI Automation worker exited before starting")))?;
    Ok(Worker { tx })
}

fn borrow_worker() -> Result<Worker, Error> {
    let pooled = IDLE_WORKERS.lock().unwrap_or_else(|e| e.into_inner()).pop();
    match pooled {
        Some(w) => Ok(w),
        None => spawn_pooled_worker(),
    }
}

pub(super) fn return_worker(worker: Worker) {
    let mut pool = IDLE_WORKERS.lock().unwrap_or_else(|e| e.into_inner());
    if pool.len() < MAX_IDLE_WORKERS {
        pool.push(worker);
    }
}

pub(super) fn dispatch_worker(req: WorkerRequest) -> Result<Worker, Error> {
    let worker = borrow_worker()?;
    match worker.tx.send(req) {
        Ok(()) => Ok(worker),
        Err(mpsc::SendError(req)) => {
            let fresh = spawn_pooled_worker()?;
            fresh
                .tx
                .send(req)
                .map_err(|_| internal("UI Automation worker unavailable"))?;
            Ok(fresh)
        }
    }
}

/// Runs `job` on a pooled COM worker thread. Returns `None` if it is still
/// running `limit + GRACE` later (cancelling and detaching the stuck worker).
pub fn on_worker<T: Send + 'static>(
    limit: Duration,
    retry_searches: bool,
    job: impl FnOnce(&Ctx, &AtomicBool) -> T + Send + 'static,
    failed: impl FnOnce(Error) -> T + Send + 'static,
) -> Option<T> {
    let cancel = Arc::new(AtomicBool::new(false));
    let job_cancel = cancel.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let req = WorkerRequest {
        op: journal::current(),
        retry_searches,
        job: Box::new(move |ctx| {
            let _ = tx.send(job(ctx, &job_cancel));
        }),
    };
    let worker = match dispatch_worker(req) {
        Ok(w) => w,
        Err(e) => return Some(failed(e)),
    };
    match rx.recv_timeout(limit + GRACE) {
        Ok(result) => {
            return_worker(worker);
            Some(result)
        }
        Err(_) => {
            cancel.store(true, Ordering::Relaxed);
            None
        }
    }
}

pub(super) fn stuck(what: &str, limit: Duration) -> Error {
    Error::new(
        ErrorCode::Timeout,
        format!(
            "UI Automation did not answer within {} ms while {what}; the app is busy or one of its UI Automation calls hangs",
            (limit + GRACE).as_millis()
        ),
    )
}

// Level-order walking --------------------------------------------------------

#[derive(Clone, Copy)]
pub(super) struct WalkOptions {
    pub detail: Detail,
    pub max_depth: usize,
    pub max_nodes: usize,
    pub deadline: Instant,
    pub build_paths: bool,
}

impl WalkOptions {
    pub(super) fn slim_search(deadline: Instant) -> Self {
        Self {
            detail: Detail::Slim,
            max_depth: usize::MAX,
            max_nodes: MAX_NODES,
            deadline,
            build_paths: false,
        }
    }
}

pub(super) struct Walk {
    pub nodes: Vec<(Node, IUIAutomationElement)>,
    /// Why the walk stopped early, if it did: `deadline` or `limit`.
    pub stopped: Option<&'static str>,
    pub depth_limited: bool,
}

/// Reads the tree under `root` one level at a time until `opts` or `cancel`
/// stops it. When `sink` is given, nodes are moved into `sink` in per-parent
/// batches (and `out.nodes` stays empty) to avoid cloning every node.
pub(super) fn walk(
    ctx: &Ctx,
    root: &IUIAutomationElement,
    window: isize,
    opts: WalkOptions,
    cancel: &AtomicBool,
    sink: Option<&Mutex<Vec<Node>>>,
) -> Walk {
    let max_nodes = opts.max_nodes.min(MAX_NODES);
    let request = ctx.cache_request(opts.detail);
    let mut out = Walk {
        nodes: Vec::new(),
        stopped: None,
        depth_limited: false,
    };
    let base_window = ctx.read_node(root, opts.detail, 0, "", window).window;
    let mut queue = std::collections::VecDeque::new();
    if opts.max_depth > 0 {
        queue.push_back((root.clone(), 0usize, String::new(), base_window));
    } else {
        out.depth_limited = true;
    }
    let mut count = 0usize;
    let mut batch = Vec::new();
    while let Some((parent, depth, path, parent_window)) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= opts.deadline {
            out.stopped = Some("deadline");
            break;
        }
        let child_depth = depth + 1;
        let children = ctx.children_with(&parent, request);
        if sink.is_some() {
            batch.clear();
            batch.reserve(children.len());
        }
        for child in children {
            if count >= max_nodes {
                out.stopped = Some("limit");
                break;
            }
            let node = ctx.read_node(&child, opts.detail, child_depth, &path, parent_window);
            count += 1;
            if child_depth >= opts.max_depth {
                out.depth_limited = true;
            } else if !leaf(node.type_id) {
                let child_path = if !opts.build_paths {
                    String::new()
                } else if path.is_empty() {
                    node.label()
                } else {
                    format!("{path} > {}", node.label())
                };
                queue.push_back((child.clone(), child_depth, child_path, node.window));
            }
            if sink.is_some() {
                batch.push(node);
            } else {
                out.nodes.push((node, child));
            }
        }
        if let Some(sink) = sink {
            if !batch.is_empty() {
                sink.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .append(&mut batch);
            }
        }
        if out.stopped.is_some() {
            break;
        }
    }
    out
}
