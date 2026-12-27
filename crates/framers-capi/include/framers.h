#ifndef FRAMERS_H
#define FRAMERS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct FramersPool FramersPool;
typedef struct FramersFrame FramersFrame;

typedef struct FramersPoolHandle {
    uint64_t pool_id;
    uint32_t index;
    uint64_t generation;
} FramersPoolHandle;

typedef struct FramersPoolStats {
    uint64_t capacity;
    uint64_t max_capacity;
    uint64_t in_use;
    uint64_t free;
    uint64_t total_acquires;
    uint64_t total_releases;
    uint64_t fresh_allocs;
    uint64_t reuse_hits;
    uint64_t rejected_double_free;
    uint64_t rejected_stale;
    uint64_t oom_rejections;
} FramersPoolStats;

/* Pixel format constants */
enum FramersPixelFormat {
    FRAMERS_PIX_YUV420P = 0,
    FRAMERS_PIX_YUV422P = 1,
    FRAMERS_PIX_YUV444P = 2,
    FRAMERS_PIX_NV12 = 3,
    FRAMERS_PIX_P010LE = 4,
    FRAMERS_PIX_RGB24 = 5,
    FRAMERS_PIX_RGBA8 = 6,
    FRAMERS_PIX_RGBAF32 = 7,
};

/* Error codes (0 = OK, negative = error) */
enum FramersStatus {
    FRAMERS_OK = 0,
    FRAMERS_ERR_NULL = -1,
    FRAMERS_ERR_INVALID = -2,
    FRAMERS_ERR_OOM = -3,
    FRAMERS_ERR_STALE = -4,
    FRAMERS_ERR_DOUBLE_FREE = -5,
    FRAMERS_ERR_PANIC = -99,
};

const char *framers_version(void);
int32_t framers_layout_total_bytes(uint32_t width, uint32_t height, uint32_t format, size_t alignment, size_t *out_bytes);

FramersPool *framers_pool_new(size_t buffer_size, size_t alignment, size_t max_capacity);
void framers_pool_free(FramersPool *pool);
int32_t framers_pool_stats(const FramersPool *pool, FramersPoolStats *out_stats);

FramersFrame *framers_frame_new_video(uint32_t width, uint32_t height, uint32_t format, size_t alignment);
FramersFrame *framers_frame_new_video_pooled(uint32_t width, uint32_t height, uint32_t format, size_t alignment, FramersPool *pool);
FramersFrame *framers_frame_clone_ref(const FramersFrame *frame);
void framers_frame_free(FramersFrame *frame);
int32_t framers_frame_return_to_pool(FramersFrame *frame, FramersPool *pool);
int32_t framers_frame_make_writable(FramersFrame *frame);
int32_t framers_frame_is_writable(const FramersFrame *frame);
size_t framers_frame_ref_count(const FramersFrame *frame);
size_t framers_frame_plane_count(const FramersFrame *frame);
size_t framers_frame_plane_stride(const FramersFrame *frame, size_t plane_index);
int32_t framers_frame_set_cll(FramersFrame *frame, uint32_t max_cll, uint32_t max_fall);
int32_t framers_frame_get_cll(const FramersFrame *frame, uint32_t *out_max_cll, uint32_t *out_max_fall);
int32_t framers_frame_set_display_matrix_rotation(FramersFrame *frame, int32_t degrees);
size_t framers_frame_side_data_json(const FramersFrame *frame, char *buf, size_t cap);

#ifdef __cplusplus
}
#endif

#endif /* FRAMERS_H */
