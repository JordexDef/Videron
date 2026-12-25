#pragma once
typedef char *(*vd_next_fn)(void);
typedef void (*vd_release_fn)(char *);
typedef int (*vd_event_fn)(const char *);
void vd_ext_signal(void);
int vd_ext_run(const char *trusted, const char *rules, const char *directory,
               vd_next_fn next, vd_release_fn release, vd_event_fn event);
