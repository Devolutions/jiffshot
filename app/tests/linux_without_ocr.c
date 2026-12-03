#define _GNU_SOURCE
#include <link.h>
#include <string.h>
#include <unistd.h>

unsigned int la_version(unsigned int version)
{
    (void)version;
    return LAV_CURRENT;
}

/* Deny both startup dependencies and dlopen searches without changing the host. */
char *la_objsearch(const char *name, uintptr_t *cookie, unsigned int flag)
{
    (void)cookie;
    (void)flag;
    const char *base = strrchr(name, '/');
    base = base ? base + 1 : name;
    if (strncmp(base, "libtesseract.so", sizeof("libtesseract.so") - 1) == 0 ||
        strncmp(base, "liblept.so", sizeof("liblept.so") - 1) == 0 ||
        strncmp(base, "libleptonica.so", sizeof("libleptonica.so") - 1) == 0) {
        static const char message[] = "jiffshot-test: blocked OCR library\n";
        (void)write(STDERR_FILENO, message, sizeof(message) - 1);
        return NULL;
    }
    return (char *)name;
}
