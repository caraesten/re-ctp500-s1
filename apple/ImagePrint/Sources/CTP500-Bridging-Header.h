#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

intptr_t ctp500_encode_image_job(
    const uint8_t *pixels, uint32_t width, uint32_t height, uint32_t feed_lines,
    uint8_t *out, size_t cap);

intptr_t ctp500_s1_image_job(
    const uint8_t *pixels, uint32_t width, uint32_t height,
    uint32_t density, uint32_t feed_dots,
    uint8_t *out, size_t cap);

intptr_t ctp500_atkinson(
    const uint8_t *gray, uint32_t width, uint32_t height,
    uint8_t *out, size_t cap);

intptr_t ctp500_floyd_steinberg(
    const uint8_t *gray, uint32_t width, uint32_t height,
    uint8_t *out, size_t cap);

const char *ctp500_version(void);

#ifdef __cplusplus
}
#endif
