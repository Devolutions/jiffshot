//! What [`crate::vm`] is built on: publishing values to signals from any
//! thread, keeping published values from echoing back into the model, model
//! cells, and collections of element models.

use rustolonia::{AppScope, Effect, Result, Signal};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use std::thread::ThreadId;

static UI: OnceLock<(ThreadId, AppScope)> = OnceLock::new();

thread_local! {
    /// Set while the model's values are written to signals.
    static PUBLISHING: Cell<u32> = const { Cell::new(0) };
    static SIGNALS: RefCell<Vec<Box<dyn std::any::Any>>> = const { RefCell::new(Vec::new()) };
}

/// A sendable address, not a reactive handle. Resolve it only on its owning
/// thread; values and callbacks cross the dispatcher, never `Signal` itself.
pub struct Published<T: 'static> {
    index: usize,
    thread: ThreadId,
    marker: std::marker::PhantomData<fn() -> T>,
}

impl<T> Copy for Published<T> {}
impl<T> Clone for Published<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> std::fmt::Debug for Published<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Published")
            .field("index", &self.index)
            .field("thread", &self.thread)
            .finish()
    }
}
impl<T> PartialEq for Published<T> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && self.thread == other.thread
    }
}
impl<T> Eq for Published<T> {}

impl<T> Published<T> {
    pub fn new(value: T) -> Self {
        let signal = Signal::new(value);
        let index = SIGNALS.with(|signals| {
            let mut signals = signals.borrow_mut();
            let index = signals.len();
            signals.push(Box::new(signal));
            index
        });
        Self {
            index,
            thread: std::thread::current().id(),
            marker: std::marker::PhantomData,
        }
    }

    pub fn local(self) -> Signal<T> {
        assert_eq!(
            self.thread,
            std::thread::current().id(),
            "published signal accessed off its UI thread"
        );
        SIGNALS.with(|signals| {
            *signals.borrow()[self.index]
                .downcast_ref::<Signal<T>>()
                .expect("published signal type")
        })
    }

    pub fn get(self) -> T
    where
        T: Clone,
    {
        self.local().get()
    }
    pub fn get_untracked(self) -> T
    where
        T: Clone,
    {
        self.local().get_untracked()
    }
    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        self.local().with(f)
    }
    pub fn with_untracked<R>(self, f: impl FnOnce(&T) -> R) -> R {
        self.local().with_untracked(f)
    }
    pub fn set(self, value: T) {
        self.local().set(value);
    }
    pub fn set_if_changed(self, value: T)
    where
        T: PartialEq,
    {
        self.local().set_if_changed(value);
    }
    pub fn update(self, f: impl FnOnce(&mut T)) {
        self.local().update(f);
    }
    pub fn two_way(self) -> rustolonia::TwoWay<T> {
        self.local().two_way()
    }
}

impl<T: Clone> rustolonia::view::IntoProp<T, rustolonia::view::markers::SignalMarker> for Published<T> {
    fn into_prop(self) -> rustolonia::view::PropBinding<T> {
        self.local().into_prop()
    }
}

impl rustolonia::view::IntoProp<Option<String>, rustolonia::view::markers::SignalOptionMarker> for Published<String> {
    fn into_prop(self) -> rustolonia::view::PropBinding<Option<String>> {
        self.local().into_prop()
    }
}

impl rustolonia::view::IntoProp<Option<bool>, rustolonia::view::markers::SignalOptionMarker> for Published<bool> {
    fn into_prop(self) -> rustolonia::view::PropBinding<Option<bool>> {
        self.local().into_prop()
    }
}

/// Remembers the UI thread and how to reach it; call once, from it, before
/// any sink is used.
pub fn install(scope: &AppScope) {
    let _ = UI.set((std::thread::current().id(), scope.clone()));
}

pub fn on_ui_thread() -> bool {
    UI.get().is_some_and(|(id, _)| *id == std::thread::current().id())
}

/// Runs `f` on the UI thread: now when already there, otherwise posted.
pub fn on_ui(f: impl FnOnce() + Send + 'static) -> Result<()> {
    if on_ui_thread() {
        f();
        Ok(())
    } else {
        let (_, scope) = UI.get().ok_or(rustolonia::Error::NoUiContext)?;
        scope.post(f)
    }
}

/// Whether the model is publishing right now: a control changed by that is
/// not a user's edit.
pub fn publishing() -> bool {
    PUBLISHING.with(|p| p.get() > 0)
}

/// Runs `f` as part of publishing (see [`publishing`]).
pub fn as_publisher<R>(f: impl FnOnce() -> R) -> R {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            PUBLISHING.with(|p| p.set(p.get() - 1));
        }
    }
    PUBLISHING.with(|p| p.set(p.get() + 1));
    let _guard = Guard;
    f()
}

/// Sets `signal` to `value` when it differs, from any thread.
pub fn publish<T: PartialEq + Send + 'static>(signal: Published<T>, value: T) -> Result<()> {
    on_ui(move || as_publisher(|| signal.set_if_changed(value)))
}

/// Sets `signal` to `value` and notifies subscribers even when equal, from any thread.
pub fn publish_always<T: Send + 'static>(signal: Published<T>, value: T) -> Result<()> {
    on_ui(move || as_publisher(|| signal.set(value)))
}

/// Changes `signal`'s value in place, from any thread.
pub fn publish_update<T: Send + 'static>(signal: Published<T>, f: impl FnOnce(&mut T) + Send + 'static) -> Result<()> {
    on_ui(move || as_publisher(|| signal.update(f)))
}

/// A model shared by its window's controls. Calls that arrive while it is
/// already in a call (a control echoing what the model just published) are
/// dropped.
pub struct ModelCell<M: ?Sized>(Rc<RefCell<Box<M>>>);

impl<M: ?Sized> Clone for ModelCell<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<M: ?Sized> ModelCell<M> {
    pub fn new(model: Box<M>) -> Self {
        Self(Rc::new(RefCell::new(model)))
    }

    /// Runs `f` on the model unless it is busy.
    pub fn call(&self, f: impl FnOnce(&mut M) -> Result<()>) -> Result<()> {
        match self.0.try_borrow_mut() {
            Ok(mut model) => f(&mut model),
            Err(_) => Ok(()),
        }
    }

    /// Like [`ModelCell::call`], for control callbacks that cannot return an
    /// error: a failing call is logged.
    pub fn run(&self, f: impl FnOnce(&mut M) -> Result<()>) {
        if let Err(error) = self.call(f) {
            eprintln!("view-model call failed: {error:?}");
        }
    }
}

/// Calls the model's setter when a control changes `signal` (a two-way
/// binding), but not for values the model published.
pub fn watch<T, M: ?Sized + 'static>(
    signal: Published<T>,
    model: &ModelCell<M>,
    set: impl Fn(&mut M, T) -> Result<()> + 'static,
) -> Result<()>
where
    T: Clone + 'static,
{
    let model = model.clone();
    let first = Cell::new(true);
    Effect::new(move || {
        let value = signal.get();
        if first.replace(false) || publishing() {
            return Ok(());
        }
        model.run(|m| set(m, value));
        Ok(())
    })?;
    Ok(())
}

// ---- element models --------------------------------------------------------

/// One element of a model collection (a library item, a quick style): the
/// values it published and its model. Views bind to [`Element::fields`] and
/// run commands through [`Element::model`].
pub struct Element<F: 'static, M: ?Sized> {
    pub fields: Published<F>,
    pub model: ModelCell<M>,
    /// Stable for the element's life: a key for list views.
    pub key: u64,
    detach: Box<dyn Fn(&mut M) -> Result<()>>,
    reset: fn(Published<F>),
}

impl<F: 'static, M: ?Sized> Drop for Element<F, M> {
    fn drop(&mut self) {
        let detach = &self.detach;
        let _ = self.model.call(|m| detach(m));
        if recycle(self.fields, self.key) && SIGNALS.try_with(|_| ()).is_ok() {
            // Clear recycled signal payloads immediately (e.g., 600 hidden
            // library tiles) rather than holding their heap allocations until reuse.
            (self.reset)(self.fields);
        }
    }
}

/// An element's sink: usable from any thread, and harmless once the element
/// is gone (its signal may already serve another element).
pub struct ElementSink<F: 'static> {
    fields: Published<F>,
    key: u64,
}

impl<F: 'static> Clone for ElementSink<F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<F: 'static> Copy for ElementSink<F> {}

impl<F: 'static> ElementSink<F> {
    pub(crate) fn key(&self) -> u64 {
        self.key
    }
}

impl<F: 'static> std::fmt::Debug for ElementSink<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ElementSink").field("key", &self.key).finish()
    }
}

impl<F: Clone + PartialEq + 'static> ElementSink<F> {
    /// Changes the element's values, when the element still exists.
    pub fn update(&self, f: impl FnOnce(&mut F) + Send + 'static) -> Result<()> {
        let (fields, key) = (self.fields, self.key);
        on_ui(move || {
            if owner_of(fields) == Some(key) {
                let mut value = fields.get_untracked();
                f(&mut value);
                as_publisher(|| fields.set_if_changed(value));
            }
        })
    }
}

thread_local! {
    /// For each fields type: every element signal and the element it serves
    /// now (0 when free). Signals are never freed, so a library refreshed all
    /// day reuses them instead of growing.
    static SLOTS: RefCell<HashMap<std::any::TypeId, Box<dyn std::any::Any>>> = RefCell::new(HashMap::new());
    static NEXT_KEY: Cell<u64> = const { Cell::new(1) };
}

fn with_slots<F: 'static, R>(f: impl FnOnce(&mut Vec<(Published<F>, u64)>) -> R) -> R {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let entry = slots
            .entry(std::any::TypeId::of::<F>())
            .or_insert_with(|| Box::new(Vec::<(Published<F>, u64)>::new()));
        f(entry.downcast_mut().expect("slot type"))
    })
}

fn owner_of<F: 'static>(fields: Published<F>) -> Option<u64> {
    with_slots(|slots: &mut Vec<(Published<F>, u64)>| slots.iter().find(|(s, _)| *s == fields).map(|(_, k)| *k))
}

fn recycle<F: 'static>(fields: Published<F>, key: u64) -> bool {
    // At native process exit, the slot cache may already have been dropped.
    SLOTS
        .try_with(|slots| {
            let mut slots = slots.borrow_mut();
            if let Some(entries) = slots.get_mut(&std::any::TypeId::of::<F>()) {
                let entries = entries
                    .downcast_mut::<Vec<(Published<F>, u64)>>()
                    .expect("slot type");
                if let Some(slot) = entries.iter_mut().find(|(s, k)| *s == fields && *k == key) {
                    slot.1 = 0;
                    return true;
                }
            }
            false
        })
        .unwrap_or(false)
}

fn fresh<F: Default + 'static>() -> (Published<F>, u64) {
    let key = NEXT_KEY.with(|k| k.replace(k.get() + 1));
    let reused = with_slots(|slots: &mut Vec<(Published<F>, u64)>| {
        slots.iter_mut().find(|(_, k)| *k == 0).map(|slot| {
            slot.1 = key;
            slot.0
        })
    });
    let fields = match reused {
        Some(signal) => {
            signal.set(F::default());
            signal
        }
        None => {
            let signal = Published::new(F::default());
            with_slots(|slots| slots.push((signal, key)));
            signal
        }
    };
    (fields, key)
}

type Attach<M, F> = fn(&mut M, ElementSink<F>) -> Result<()>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_without_a_ui_dispatcher_returns_an_error() {
        let value = Published::new(0);
        assert!(matches!(publish(value, 1), Err(rustolonia::Error::NoUiContext)));
        assert_eq!(value.get(), 0);
    }

    #[test]
    fn published_addresses_reject_foreign_thread_arenas() {
        fn send_sync_copy<T: Send + Sync + Copy>() {}
        send_sync_copy::<Published<Rc<String>>>();
        let value = Published::new(Rc::new("UI owned".to_owned()));
        assert!(std::thread::spawn(move || {
            let _other = Published::new(Rc::new("another arena".to_owned()));
            value.local();
        }).join().is_err());
        assert_eq!(value.get().as_str(), "UI owned");
    }

    #[test]
    fn published_addresses_preserve_reactivity_and_publisher_guards() {
        let value = Published::new(String::from("before"));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let observer = seen.clone();
        let _effect = Effect::new(move || {
            observer.borrow_mut().push((value.get(), publishing()));
            Ok(())
        }).unwrap();
        as_publisher(|| value.set_if_changed(String::from("after")));
        as_publisher(|| value.set_if_changed(String::from("after")));
        as_publisher(|| value.set(String::from("after")));
        assert_eq!(&*seen.borrow(), &[
            (String::from("before"), false),
            (String::from("after"), true),
            (String::from("after"), true),
        ]);
        assert!(!publishing());
    }

    #[test]
    fn recycling_after_the_slot_cache_is_destroyed_is_safe() {
        struct LateDrop(Published<u8>);
        impl Drop for LateDrop {
            fn drop(&mut self) {
                recycle(self.0, 1);
            }
        }
        thread_local! {
            static LATE: RefCell<Option<LateDrop>> = const { RefCell::new(None) };
        }
        std::thread::spawn(|| {
            let signal = Published::new(0u8);
            LATE.with(|late| *late.borrow_mut() = Some(LateDrop(signal)));
            with_slots(|slots: &mut Vec<(Published<u8>, u64)>| slots.push((signal, 1)));
        }).join().unwrap();
    }

    #[test]
    fn library_sized_replacements_retain_identity_and_publish_once() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        struct Model {
            key: Option<u64>,
            value: usize,
            attached: Arc<AtomicUsize>,
            detached: Arc<AtomicUsize>,
        }

        fn replace(list: Published<Vec<Rc<Element<usize, Model>>>>, models: Vec<Model>) {
            Element::replace_on_ui(
                list,
                models,
                |model| model.key,
                Box::new,
                |model, sink| {
                    model.attached.fetch_add(1, Ordering::Relaxed);
                    sink.fields.set(model.value);
                    Ok(())
                },
                |model| {
                    model.detached.fetch_add(1, Ordering::Relaxed);
                    Ok(())
                },
            );
        }

        for size in [120, 600] {
            let attached = Arc::new(AtomicUsize::new(0));
            let detached = Arc::new(AtomicUsize::new(0));
            let model = |key, value| Model {
                key,
                value,
                attached: attached.clone(),
                detached: detached.clone(),
            };
            let list = Published::new(Vec::new());
            let notifications = Rc::new(Cell::new(0));
            let observed = notifications.clone();
            let _effect = Effect::new(move || {
                list.with(|_| ());
                observed.set(observed.get() + 1);
                Ok(())
            })
            .expect("observe collection publications");
            let initial = notifications.get();
            replace(list, (0..size).map(|i| model(None, i)).collect());
            assert_eq!(notifications.get() - initial, 1, "initial {size}-item list");
            assert_eq!(attached.load(Ordering::Relaxed), size);
            let originals = list.get_untracked();
            let keys: Vec<_> = originals.iter().map(|item| item.key).collect();
            let published = notifications.get();
            for _ in 0..10 {
                replace(
                    list,
                    keys.iter()
                        .enumerate()
                        .map(|(i, key)| model(Some(*key), i))
                        .collect(),
                );
            }
            assert_eq!(
                notifications.get(),
                published,
                "unchanged refresh must not publish"
            );
            assert_eq!(
                attached.load(Ordering::Relaxed),
                size,
                "unchanged tiles must not reattach"
            );
            assert!(list
                .get_untracked()
                .iter()
                .zip(&originals)
                .all(|(a, b)| Rc::ptr_eq(a, b)));
            drop(originals);

            let mut incoming = vec![model(None, size)];
            incoming.extend(
                keys.iter()
                    .take(size - 1)
                    .enumerate()
                    .map(|(i, key)| model(Some(*key), i)),
            );
            replace(list, incoming);
            assert_eq!(
                notifications.get() - published,
                1,
                "incoming capture must publish once"
            );
            assert_eq!(
                attached.load(Ordering::Relaxed),
                size + 1,
                "only the new tile attaches"
            );
            assert_eq!(
                detached.load(Ordering::Relaxed),
                1,
                "the truncated tile detaches"
            );
            assert_eq!(list.get_untracked()[0].fields.get_untracked(), size);
            assert_eq!(list.get_untracked()[1].key, keys[0]);

            let reversed: Vec<_> = list
                .get_untracked()
                .iter()
                .rev()
                .map(|item| model(Some(item.key), item.fields.get_untracked()))
                .collect();
            replace(list, reversed);
            assert_eq!(
                attached.load(Ordering::Relaxed),
                size + 1,
                "sorting retains tiles"
            );
            assert_eq!(
                list.get_untracked().last().unwrap().fields.get_untracked(),
                size
            );
            replace(list, Vec::new());
            assert!(list.get_untracked().is_empty());
            assert_eq!(
                detached.load(Ordering::Relaxed),
                size + 1,
                "clearing detaches every tile"
            );
        }
    }

    #[test]
    fn recycling_element_clears_signal_payload_immediately() {
        struct Dummy;
        let list = Published::new(Vec::<Rc<Element<String, Dummy>>>::new());
        Element::replace_on_ui(
            list,
            vec!["a large library metadata payload".to_owned()],
            |_| None,
            |_| Box::new(Dummy),
            |_model, sink| {
                sink.fields.set("a large library metadata payload".to_owned());
                Ok(())
            },
            |_| Ok(()),
        );
        let signal = list.get_untracked()[0].fields;
        assert!(!signal.get_untracked().is_empty());
        Element::replace_on_ui(
            list,
            Vec::<String>::new(),
            |_| None,
            |_| Box::new(Dummy),
            |_, _| Ok(()),
            |_| Ok(()),
        );
        assert!(
            signal.get_untracked().is_empty(),
            "recycled signal payload must be cleared when dropped"
        );
    }
}

impl<F: Clone + Default + PartialEq + 'static, M: ?Sized + 'static> Element<F, M> {
    fn make<V: Send + 'static>(
        value: V,
        boxed: fn(V) -> Box<M>,
        attach: Attach<M, F>,
        detach: fn(&mut M) -> Result<()>,
    ) -> Rc<Self> {
        let (fields, key) = fresh::<F>();
        let model = ModelCell::new(boxed(value));
        if let Err(error) = model.call(|m| attach(m, ElementSink { fields, key })) {
            eprintln!("attaching an element failed: {error:?}");
        }
        Rc::new(Self {
            fields,
            model,
            key,
            detach: Box::new(detach),
            reset: |fields| as_publisher(|| fields.set(F::default())),
        })
    }

    pub fn add<V: Send + 'static>(
        list: Published<Vec<Rc<Self>>>,
        value: V,
        boxed: fn(V) -> Box<M>,
        attach: Attach<M, F>,
        detach: fn(&mut M) -> Result<()>,
    ) -> Result<()> {
        on_ui(move || {
            let element = Self::make(value, boxed, attach, detach);
            as_publisher(|| list.update(|l| l.push(element)));
        })
    }

    pub fn clear(list: Published<Vec<Rc<Self>>>) -> Result<()> {
        on_ui(move || {
            let mut old = Vec::new();
            as_publisher(|| list.update(|l| old = std::mem::take(l)));
            drop(old);
        })
    }

    /// Publishes a collection once, retaining the elements whose keys are supplied.
    pub fn replace<V: Send + 'static>(
        list: Published<Vec<Rc<Self>>>,
        values: Vec<V>,
        key: fn(&V) -> Option<u64>,
        boxed: fn(V) -> Box<M>,
        attach: Attach<M, F>,
        detach: fn(&mut M) -> Result<()>,
    ) -> Result<()> {
        on_ui(move || {
            Self::replace_on_ui(list, values, key, boxed, attach, detach);
        })
    }

    fn replace_on_ui<V: Send + 'static>(
        list: Published<Vec<Rc<Self>>>,
        values: Vec<V>,
        key: fn(&V) -> Option<u64>,
        boxed: fn(V) -> Box<M>,
        attach: Attach<M, F>,
        detach: fn(&mut M) -> Result<()>,
    ) {
        let old = list.get_untracked();
        let mut retained: HashMap<u64, Rc<Self>> = old
            .iter()
            .map(|element| (element.key, element.clone()))
            .collect();
        let next: Vec<_> = values
            .into_iter()
            .map(|value| {
                key(&value)
                    .and_then(|key| retained.remove(&key))
                    .unwrap_or_else(|| Self::make(value, boxed, attach, detach))
            })
            .collect();
        if old.len() != next.len() || old.iter().zip(&next).any(|(a, b)| a.key != b.key) {
            as_publisher(|| list.set(next));
        }
    }
}
