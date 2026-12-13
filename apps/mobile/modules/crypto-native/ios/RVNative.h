#pragma once
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>

int64_t rvwa_open(const char *, const uint8_t *, int32_t, void (*)(int64_t, const char *));
void rvwa_connect(int64_t);
int32_t rvwa_handle(int64_t, const char *);
void rvwa_close(int64_t);
bool rv_voice_note(const int16_t *, size_t, const char *);
bool rv_zip(const char *, const char *);
char *rv_canvas(const char *, const char *, const char *, const char *, int64_t);
void rv_free(char *);
int64_t rv_call_open(const char *);
char *rv_call_poll(int64_t);
void rv_call_command(int64_t, const char *, const char *, const char *);
void *rv_noise_open(void);
float rv_noise_apply(void *, int16_t *);
void rv_noise_close(void *);
