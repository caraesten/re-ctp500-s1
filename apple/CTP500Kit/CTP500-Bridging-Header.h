#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

intptr_t ctp500_status_request_channel(uint8_t channel, uint8_t *out, size_t cap);

intptr_t ctp500_encode_text_job(
    const uint8_t *text, size_t text_len,
    uint32_t align, uint32_t bold,
    uint32_t width_scale, uint32_t height_scale, uint32_t feed_lines,
    uint8_t *out, size_t cap);

intptr_t ctp500_encode_image_job(
    const uint8_t *pixels, uint32_t width, uint32_t height, uint32_t feed_lines,
    uint8_t *out, size_t cap);

intptr_t ctp500_parse_status_json(
    const uint8_t *data, size_t len, uint8_t *out, size_t cap);

const char *ctp500_version(void);

#ifdef __cplusplus
}
#endif
