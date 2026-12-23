/* Minimal single-threaded host for darktable's dwt.c reference fixture. */
#include <assert.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define DT_OMP_FOR(...)
#define DT_OMP_SIMD(...)
#define for_each_channel(c, ...) for(size_t c = 0; c < 4; c++)
#define DT_IMGSZ_INPUT 0x10000
#define DT_IMGSZ_CLEARBUF 0x20000
#define DT_IMGSZ_WIDTH 0x40000
#define DT_IMGSZ_PERTHREAD 0x80000
#define dt_get_perthread(p, size) (p)
#define dt_free_align(p) free(p)
#define dt_print(...) ((void)0)

typedef struct dt_iop_roi_t { int x, y, width, height; } dt_iop_roi_t;

static inline int dt_iop_alloc_image_buffers(void *module, const dt_iop_roi_t *in,
                                             const dt_iop_roi_t *out, ...)
{
  (void)module;
  (void)out;
  va_list args;
  va_start(args, out);
  for(;;)
  {
    const int flags = va_arg(args, int);
    float **ptr = va_arg(args, float **);
    if(flags == 0) break;
    const size_t channels = flags & 0xffff;
    const size_t count = channels * in->width * ((flags & DT_IMGSZ_WIDTH) ? 1 : in->height);
    *ptr = calloc(count, sizeof(float));
    if(!*ptr) abort();
    if(flags & DT_IMGSZ_PERTHREAD) *va_arg(args, size_t *) = count;
  }
  va_end(args);
  return 1;
}

static inline void dt_iop_image_copy_by_size(float *out, const float *in,
                                              size_t w, size_t h, size_t ch)
{
  memcpy(out, in, w * h * ch * sizeof(float));
}

static inline void dt_iop_image_add_image(float *out, const float *in,
                                           size_t w, size_t h, size_t ch)
{
  for(size_t i = 0; i < w * h * ch; i++) out[i] += in[i];
}
