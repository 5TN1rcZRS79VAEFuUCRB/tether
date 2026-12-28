// A program that runs with this sees another time: SHIFT seconds away from now.
// week.py builds it and puts it into the server and the friends' programs.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <time.h>

static int shifted(int (*real)(clockid_t, struct timespec *), clockid_t clock, struct timespec *now) {
    int result = real(clock, now);
    const char *shift = getenv("SHIFT");
    if (clock == CLOCK_REALTIME && shift) now->tv_sec += atol(shift);
    return result;
}

#ifdef __APPLE__
static int another_time(clockid_t clock, struct timespec *now) { return shifted(clock_gettime, clock, now); }

__attribute__((used, section("__DATA,__interpose"))) static const struct {
    const void *mine, *theirs;
} instead = {(const void *)another_time, (const void *)clock_gettime};
#else
int clock_gettime(clockid_t clock, struct timespec *now) {
    return shifted(dlsym(RTLD_NEXT, "clock_gettime"), clock, now);
}
#endif
