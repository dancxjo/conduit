/* Native PCM fixture glue. No product provider registration. */
#define _POSIX_C_SOURCE 200809L
#include <alsa/asoundlib.h>
#include <alloca.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>

struct speaker {
    snd_pcm_t *pcm;
    snd_pcm_status_t *status;
};

void close_speaker(struct speaker *speaker) {
    if (speaker == NULL) return;
    if (speaker->pcm != NULL) {
        snd_pcm_drop(speaker->pcm);
        snd_pcm_close(speaker->pcm);
    }
    if (speaker->status != NULL) snd_pcm_status_free(speaker->status);
    free(speaker);
}

static int open_output(struct speaker **output, const char *device) {
    struct speaker *speaker = calloc(1, sizeof(*speaker));
    if (speaker == NULL) return -ENOMEM;

    int result = snd_pcm_open(&speaker->pcm, device,
                             SND_PCM_STREAM_PLAYBACK, SND_PCM_NONBLOCK);
    if (result < 0) goto fail;
    result = snd_pcm_set_params(speaker->pcm, SND_PCM_FORMAT_S16_LE,
                                SND_PCM_ACCESS_RW_INTERLEAVED, 2, 48000, 0, 450000);
    if (result < 0) goto fail;

    snd_pcm_sw_params_t *software;
    snd_pcm_sw_params_alloca(&software);
    result = snd_pcm_sw_params_current(speaker->pcm, software);
    if (result < 0) goto fail;
    result = snd_pcm_sw_params_set_tstamp_mode(speaker->pcm, software, SND_PCM_TSTAMP_ENABLE);
    if (result < 0) goto fail;
    result = snd_pcm_sw_params_set_tstamp_type(speaker->pcm, software, SND_PCM_TSTAMP_TYPE_MONOTONIC);
    if (result < 0) goto fail;
    result = snd_pcm_sw_params_set_start_threshold(speaker->pcm, software, 12000);
    if (result < 0) goto fail;
    result = snd_pcm_sw_params(speaker->pcm, software);
    if (result < 0) goto fail;

    result = snd_pcm_status_malloc(&speaker->status);
    if (result < 0) goto fail;
    *output = speaker;
    return 0;
fail:
    close_speaker(speaker);
    return result;
}

int open_speaker(struct speaker **output) {
    return open_output(output, "hw:CARD=Device,DEV=0");
}

int open_loopback_speaker(struct speaker **output) {
    return open_output(output, "hw:CARD=PeteFixture,DEV=1,SUBDEV=1");
}

/* A pending write leaves the caller's reservation uncommitted. */
int64_t write_speaker(struct speaker *speaker, const int16_t *stereo, size_t frames) {
    const snd_pcm_sframes_t accepted = snd_pcm_writei(speaker->pcm, stereo, frames);
    return accepted == -EAGAIN ? 0 : accepted;
}

/* A delay and timestamp from the same status call; 0 means not available. */
int observe_speaker(struct speaker *speaker, int64_t *delay, uint64_t *timestamp_ns) {
    const int result = snd_pcm_status(speaker->pcm, speaker->status);
    if (result < 0) return result;
    const snd_pcm_state_t state = snd_pcm_status_get_state(speaker->status);
    if (state == SND_PCM_STATE_PREPARED) return 0;
    if (state != SND_PCM_STATE_RUNNING) {
        fprintf(stderr, "ALSA speaker state: %s\n", snd_pcm_state_name(state));
        return -EPIPE;
    }
    snd_htimestamp_t timestamp;
    snd_pcm_status_get_htstamp(speaker->status, &timestamp);
    if (timestamp.tv_sec == 0 && timestamp.tv_nsec == 0) return 0;
    if (timestamp.tv_sec < 0 || timestamp.tv_nsec < 0 || timestamp.tv_nsec >= 1000000000)
        return -EINVAL;
    *delay = snd_pcm_status_get_delay(speaker->status);
    *timestamp_ns = (uint64_t)timestamp.tv_sec * 1000000000 + (uint64_t)timestamp.tv_nsec;
    return 1;
}


static int open_input(struct speaker **output, const char *device) {
    struct speaker *capture = calloc(1, sizeof(*capture));
    if (capture == NULL) return -ENOMEM;
    int result = snd_pcm_open(&capture->pcm, device,
                             SND_PCM_STREAM_CAPTURE, SND_PCM_NONBLOCK);
    if (result < 0) goto fail;
    result = snd_pcm_set_params(capture->pcm, SND_PCM_FORMAT_S16_LE,
                                SND_PCM_ACCESS_RW_INTERLEAVED, 1, 16000, 1, 450000);
    if (result < 0) goto fail;
    snd_pcm_sw_params_t *software;
    snd_pcm_sw_params_alloca(&software);
    result = snd_pcm_sw_params_current(capture->pcm, software);
    if (result < 0) goto fail;
    result = snd_pcm_sw_params_set_tstamp_mode(capture->pcm, software, SND_PCM_TSTAMP_ENABLE);
    if (result < 0) goto fail;
    result = snd_pcm_sw_params_set_tstamp_type(capture->pcm, software, SND_PCM_TSTAMP_TYPE_MONOTONIC);
    if (result < 0) goto fail;
    result = snd_pcm_sw_params(capture->pcm, software);
    if (result < 0) goto fail;
    result = snd_pcm_status_malloc(&capture->status);
    if (result < 0) goto fail;
    result = snd_pcm_start(capture->pcm);
    if (result < 0) goto fail;
    *output = capture;
    return 0;
fail:
    close_speaker(capture);
    return result;
}

int open_loopback_capture(struct speaker **output) {
    return open_input(output, "plughw:CARD=PeteFixture,DEV=0,SUBDEV=1");
}

int open_usb_capture(struct speaker **output) {
    return open_input(output, "plughw:CARD=Device,DEV=0");
}

int64_t read_capture(struct speaker *capture, int16_t *mono, size_t frames) {
    const snd_pcm_sframes_t count = snd_pcm_readi(capture->pcm, mono, frames);
    return count == -EAGAIN ? 0 : count;
}

int observe_capture(struct speaker *capture, uint64_t *available, uint64_t *timestamp_ns) {
    const int result = snd_pcm_status(capture->pcm, capture->status);
    if (result < 0) return result;
    if (snd_pcm_status_get_state(capture->status) != SND_PCM_STATE_RUNNING) return -EPIPE;
    snd_htimestamp_t timestamp;
    snd_pcm_status_get_htstamp(capture->status, &timestamp);
    if (timestamp.tv_sec == 0 && timestamp.tv_nsec == 0) return 0;
    if (timestamp.tv_sec < 0 || timestamp.tv_nsec < 0 || timestamp.tv_nsec >= 1000000000)
        return -EINVAL;
    *available = snd_pcm_status_get_avail(capture->status);
    *timestamp_ns = (uint64_t)timestamp.tv_sec * 1000000000 + (uint64_t)timestamp.tv_nsec;
    return 1;
}
