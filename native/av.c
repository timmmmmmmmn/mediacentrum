// Dunne laag om FFmpeg: openen, lezen, spoelen, opnemen, miniaturen. De rest gebeurt in Rust.
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>
#include <libavutil/imgutils.h>
#include <libavutil/display.h>
#include <libavutil/hwcontext.h>
#include <libavutil/time.h>
#include <libavutil/opt.h>
#include <libswscale/swscale.h>
#include <libswresample/swresample.h>
#include <string.h>

typedef struct Av {
    AVFormatContext *fmt;
    AVCodecContext *vdec, *adec, *sdec;
    int vi, ai, si;
    AVPacket *pkt;
    AVFrame *frame, *sw, *conv;
    struct SwsContext *sws;
    SwrContext *swr;
    int out_rate;
    float *abuf; int abuf_cap;
    int state;               // 0 = pakket lezen, 1 = beeld uit decoder, 2 = geluid uit decoder
    int draining;
    double start;
    int rotation;
    volatile int *abort;
    int64_t deadline;
    AVFormatContext *rec; int *rec_map; int64_t rec_base; int rec_ready;
    char sub[1024];
} Av;

typedef struct AvOut {
    int kind;                // 1 beeld, 2 geluid, 3 ondertitel
    double pts, dur;
    uint8_t *data[3]; int stride[3];
    int width, height, format; // 0 = I420, 1 = NV12
    int full_range, matrix;    // matrix: 0 = BT.601, 1 = BT.709, 2 = BT.2020
    float *samples; int nsamples;
    char *text;
} AvOut;

typedef struct AvInfo {
    double duration; int has_video, has_audio, width, height, rotation, audio_tracks, sub_tracks, seekable, has_cover;
    double sar;
} AvInfo;

static int interrupted(void *p) {
    Av *a = p;
    if (a->abort && *a->abort) return 1;
    return a->deadline && av_gettime_relative() > a->deadline;
}
static void arm(Av *a, int secs) { a->deadline = secs ? av_gettime_relative() + (int64_t)secs * 1000000 : 0; }

static enum AVPixelFormat pick_hw(AVCodecContext *c, const enum AVPixelFormat *f) {
    for (const enum AVPixelFormat *p = f; *p != AV_PIX_FMT_NONE; p++)
        if (*p == AV_PIX_FMT_VIDEOTOOLBOX || *p == AV_PIX_FMT_D3D11) return *p;
    return f[0];
}

static AVCodecContext *open_dec(AVStream *st, int hw) {
    const AVCodec *c = avcodec_find_decoder(st->codecpar->codec_id);
    if (!c) return NULL;
    AVCodecContext *x = avcodec_alloc_context3(c);
    if (!x) return NULL;
    avcodec_parameters_to_context(x, st->codecpar);
    x->pkt_timebase = st->time_base;
    x->thread_count = 0;
    if (hw) {
        AVBufferRef *dev = NULL;
        enum AVHWDeviceType t = AV_HWDEVICE_TYPE_VIDEOTOOLBOX;
#ifdef _WIN32
        t = AV_HWDEVICE_TYPE_D3D11VA;
#endif
        if (av_hwdevice_ctx_create(&dev, t, NULL, NULL, 0) >= 0) { x->hw_device_ctx = dev; x->get_format = pick_hw; }
    }
    if (avcodec_open2(x, c, NULL) < 0) { avcodec_free_context(&x); return NULL; }
    return x;
}

void mc_close(Av *a);
void mc_rec_stop(Av *a);

Av *mc_open(const char *url, const char *ua, const char *headers, int want_video, int hw, int out_rate, volatile int *abort, char *err, int errlen) {
    av_log_set_level(AV_LOG_ERROR);
    Av *a = calloc(1, sizeof *a);
    a->abort = abort; a->vi = a->ai = a->si = -1; a->out_rate = out_rate;
    a->fmt = avformat_alloc_context();
    a->fmt->interrupt_callback.callback = interrupted; a->fmt->interrupt_callback.opaque = a;
    AVDictionary *o = NULL;
    if (ua && *ua) av_dict_set(&o, "user_agent", ua, 0);
    if (headers && *headers) av_dict_set(&o, "headers", headers, 0);
    if (!strncmp(url, "http", 4)) {
        av_dict_set(&o, "reconnect", "1", 0);
        // Geen reconnect_streamed: stuurt een server geen lengte mee (veel zenderlijsten), dan ziet
        // FFmpeg elk gewoon einde als storing en blijft eindeloos opnieuw verbinden.
        av_dict_set(&o, "reconnect_on_network_error", "1", 0);
        av_dict_set(&o, "reconnect_delay_max", "4", 0);
        av_dict_set(&o, "rw_timeout", "15000000", 0);
    }
    a->fmt->probesize = 3000000; a->fmt->max_analyze_duration = 3000000;
    arm(a, 25);
    int r = avformat_open_input(&a->fmt, url, NULL, &o);
    av_dict_free(&o);
    if (r < 0) { av_strerror(r, err, errlen); a->fmt = NULL; free(a); return NULL; }
    r = avformat_find_stream_info(a->fmt, NULL);
    if (r < 0) { av_strerror(r, err, errlen); mc_close(a); return NULL; }
    a->deadline = 0;
    a->ai = av_find_best_stream(a->fmt, AVMEDIA_TYPE_AUDIO, -1, -1, NULL, 0);
    int v = av_find_best_stream(a->fmt, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
    if (v >= 0 && !(a->fmt->streams[v]->disposition & AV_DISPOSITION_ATTACHED_PIC)) a->vi = v;
    if (a->vi >= 0 && want_video) {
        AVStream *st = a->fmt->streams[a->vi];
        a->vdec = open_dec(st, hw);
        const AVPacketSideData *sd = av_packet_side_data_get(st->codecpar->coded_side_data, st->codecpar->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
        if (sd && sd->size >= 36) { double d = av_display_rotation_get((int32_t *)sd->data); if (d == d) a->rotation = (((int)(-d + (d < 0 ? 45 : -45)) / 90 * 90) % 360 + 360) % 360; }
    }
    if (a->ai >= 0 && out_rate) a->adec = open_dec(a->fmt->streams[a->ai], 0);
    a->start = a->fmt->start_time != AV_NOPTS_VALUE ? a->fmt->start_time / (double)AV_TIME_BASE : 0;
    a->pkt = av_packet_alloc(); a->frame = av_frame_alloc(); a->sw = av_frame_alloc(); a->conv = av_frame_alloc();
    return a;
}

void mc_info(Av *a, AvInfo *i) {
    memset(i, 0, sizeof *i);
    i->duration = a->fmt->duration > 0 ? a->fmt->duration / (double)AV_TIME_BASE : 0;
    i->has_video = a->vi >= 0; i->has_audio = a->ai >= 0; i->rotation = a->rotation; i->sar = 1;
    if (a->vi >= 0) {
        AVStream *st = a->fmt->streams[a->vi];
        i->width = st->codecpar->width; i->height = st->codecpar->height;
        AVRational s = av_guess_sample_aspect_ratio(a->fmt, st, NULL);
        if (s.num > 0 && s.den > 0) i->sar = av_q2d(s);
    }
    for (unsigned k = 0; k < a->fmt->nb_streams; k++) {
        int t = a->fmt->streams[k]->codecpar->codec_type;
        if (t == AVMEDIA_TYPE_AUDIO) i->audio_tracks++;
        if (t == AVMEDIA_TYPE_SUBTITLE) i->sub_tracks++;
        if (a->fmt->streams[k]->disposition & AV_DISPOSITION_ATTACHED_PIC) i->has_cover = 1;
    }
    i->seekable = i->duration > 0 && a->fmt->pb && (a->fmt->pb->seekable || (a->fmt->iformat && strstr(a->fmt->iformat->name, "hls")));
    if (!a->fmt->pb && i->duration > 0) i->seekable = 1;
}

const char *mc_tag(Av *a, const char *k) {
    AVDictionaryEntry *e = av_dict_get(a->fmt->metadata, k, NULL, 0);
    if (!e && a->ai >= 0) e = av_dict_get(a->fmt->streams[a->ai]->metadata, k, NULL, 0);
    return e ? e->value : NULL;
}

int mc_cover(Av *a, const uint8_t **d) {
    for (unsigned k = 0; k < a->fmt->nb_streams; k++)
        if (a->fmt->streams[k]->disposition & AV_DISPOSITION_ATTACHED_PIC) { *d = a->fmt->streams[k]->attached_pic.data; return a->fmt->streams[k]->attached_pic.size; }
    return 0;
}

static int nth(Av *a, int type, int cur) { // volgende spoor van dit type
    int n = a->fmt->nb_streams;
    for (int k = 1; k <= n; k++) { int i = ((cur < 0 ? -1 : cur) + k + n) % n; if (a->fmt->streams[i]->codecpar->codec_type == type) return i; }
    return -1;
}
void mc_track_name(Av *a, int i, char *out, int n) {
    AVDictionaryEntry *l = av_dict_get(a->fmt->streams[i]->metadata, "language", NULL, 0), *t = av_dict_get(a->fmt->streams[i]->metadata, "title", NULL, 0);
    snprintf(out, n, "%s%s%s", l ? l->value : "", l && t ? " - " : "", t ? t->value : (l ? "" : "spoor"));
}
void mc_next_audio(Av *a, char *name, int n) {
    int i = nth(a, AVMEDIA_TYPE_AUDIO, a->ai);
    if (i < 0) return;
    AVCodecContext *x = open_dec(a->fmt->streams[i], 0);
    if (!x) return;
    avcodec_free_context(&a->adec); swr_free(&a->swr); a->adec = x; a->ai = i;
    mc_track_name(a, i, name, n);
}
void mc_next_sub(Av *a, char *name, int n) {
    int i = nth(a, AVMEDIA_TYPE_SUBTITLE, a->si);
    if (a->sdec) avcodec_free_context(&a->sdec);
    if (i < 0 || (a->si >= 0 && i <= a->si)) { a->si = -1; snprintf(name, n, "uit"); return; }
    a->si = i; a->sdec = open_dec(a->fmt->streams[i], 0);
    mc_track_name(a, i, name, n);
}

static double ts(Av *a, int i, int64_t t) { return t == AV_NOPTS_VALUE ? -1 : t * av_q2d(a->fmt->streams[i]->time_base) - a->start; }

static int give_video(Av *a, AvOut *o) {
    AVFrame *f = a->frame;
    if (f->format == AV_PIX_FMT_VIDEOTOOLBOX || f->format == AV_PIX_FMT_D3D11) {
        av_frame_unref(a->sw);
        if (av_hwframe_transfer_data(a->sw, f, 0) < 0) return 0;
        av_frame_copy_props(a->sw, f);
        f = a->sw;
    }
    o->kind = 1; o->pts = ts(a, a->vi, a->frame->best_effort_timestamp);
    o->width = f->width; o->height = f->height;
    o->full_range = f->color_range == AVCOL_RANGE_JPEG || f->format == AV_PIX_FMT_YUVJ420P;
    o->matrix = f->colorspace == AVCOL_SPC_BT2020_NCL ? 2 : (f->colorspace == AVCOL_SPC_BT709 || (f->colorspace == AVCOL_SPC_UNSPECIFIED && f->height >= 720)) ? 1 : 0;
    if (f->format == AV_PIX_FMT_NV12) o->format = 1;
    else if (f->format == AV_PIX_FMT_YUV420P || f->format == AV_PIX_FMT_YUVJ420P) o->format = 0;
    else {
        a->sws = sws_getCachedContext(a->sws, f->width, f->height, f->format, f->width, f->height, AV_PIX_FMT_YUV420P, SWS_BILINEAR, NULL, NULL, NULL);
        if (!a->sws) return 0;
        if (a->conv->width != f->width || a->conv->height != f->height) {
            av_frame_unref(a->conv); a->conv->format = AV_PIX_FMT_YUV420P; a->conv->width = f->width; a->conv->height = f->height;
            if (av_frame_get_buffer(a->conv, 0) < 0) return 0;
        }
        sws_scale(a->sws, (const uint8_t *const *)f->data, f->linesize, 0, f->height, a->conv->data, a->conv->linesize);
        f = a->conv; o->format = 0;
    }
    for (int k = 0; k < 3; k++) { o->data[k] = f->data[k]; o->stride[k] = f->linesize[k]; }
    return 1;
}

static int give_audio(Av *a, AvOut *o) {
    AVFrame *f = a->frame;
    if (!a->swr) {
        AVChannelLayout st = AV_CHANNEL_LAYOUT_STEREO;
        if (swr_alloc_set_opts2(&a->swr, &st, AV_SAMPLE_FMT_FLT, a->out_rate, &f->ch_layout, f->format, f->sample_rate, 0, NULL) < 0 || swr_init(a->swr) < 0) { swr_free(&a->swr); return 0; }
    }
    int cap = swr_get_out_samples(a->swr, f->nb_samples) + 64;
    if (cap > a->abuf_cap) { a->abuf = realloc(a->abuf, cap * 8); a->abuf_cap = cap; }
    uint8_t *out[1] = {(uint8_t *)a->abuf};
    int n = swr_convert(a->swr, out, cap, (const uint8_t **)f->extended_data, f->nb_samples);
    if (n <= 0) return 0;
    o->kind = 2; o->pts = ts(a, a->ai, f->best_effort_timestamp); o->samples = a->abuf; o->nsamples = n;
    return 1;
}

static void rec_write(Av *a, AVPacket *p) {
    if (!a->rec || a->rec_map[p->stream_index] < 0) return;
    AVStream *in = a->fmt->streams[p->stream_index];
    if (!a->rec_ready) { // begin op een sleutelbeeld
        if (a->vi >= 0 && !(p->stream_index == a->vi && (p->flags & AV_PKT_FLAG_KEY))) return;
        int64_t t = p->dts != AV_NOPTS_VALUE ? p->dts : p->pts;
        if (t == AV_NOPTS_VALUE) return;
        a->rec_base = av_rescale_q(t, in->time_base, AV_TIME_BASE_Q); a->rec_ready = 1;
    }
    AVPacket *q = av_packet_clone(p);
    if (!q) return;
    int64_t base = av_rescale_q(a->rec_base, AV_TIME_BASE_Q, in->time_base);
    if (q->pts != AV_NOPTS_VALUE) q->pts -= base;
    if (q->dts != AV_NOPTS_VALUE) q->dts -= base;
    q->stream_index = a->rec_map[p->stream_index];
    av_packet_rescale_ts(q, in->time_base, a->rec->streams[q->stream_index]->time_base);
    q->pos = -1;
    av_interleaved_write_frame(a->rec, q);
    av_packet_free(&q);
}

int mc_rec_start(Av *a, const char *path, const char *title) {
    if (a->rec) return 0;
    if (avformat_alloc_output_context2(&a->rec, NULL, "matroska", path) < 0) return -1;
    a->rec_map = malloc(sizeof(int) * a->fmt->nb_streams);
    for (unsigned k = 0; k < a->fmt->nb_streams; k++) {
        a->rec_map[k] = -1;
        if ((int)k != a->vi && (int)k != a->ai) continue;
        AVStream *s = avformat_new_stream(a->rec, NULL);
        avcodec_parameters_copy(s->codecpar, a->fmt->streams[k]->codecpar);
        s->codecpar->codec_tag = 0; s->time_base = a->fmt->streams[k]->time_base;
        a->rec_map[k] = s->index;
    }
    if (title) av_dict_set(&a->rec->metadata, "title", title, 0);
    a->rec_ready = 0;
    if (avio_open(&a->rec->pb, path, AVIO_FLAG_WRITE) < 0 || avformat_write_header(a->rec, NULL) < 0) {
        if (a->rec->pb) avio_closep(&a->rec->pb);
        avformat_free_context(a->rec); a->rec = NULL; free(a->rec_map); a->rec_map = NULL; return -1;
    }
    return 0;
}
void mc_rec_stop(Av *a) {
    if (!a->rec) return;
    av_write_trailer(a->rec); avio_closep(&a->rec->pb); avformat_free_context(a->rec); a->rec = NULL; free(a->rec_map); a->rec_map = NULL;
}

static void clean_ass(const char *s, char *out, int n) { // "0,0,Default,,0,0,0,,tekst" en {\codes}
    int commas = 0; const char *p = s;
    while (*p && commas < 8) if (*p++ == ',') commas++;
    if (commas < 8) p = s;
    int k = 0, skip = 0;
    for (; *p && k < n - 1; p++) {
        if (*p == '{') skip = 1; else if (*p == '}') skip = 0;
        else if (!skip) { if (*p == '\\' && (p[1] == 'N' || p[1] == 'n')) { out[k++] = '\n'; p++; } else if (*p != '\r') out[k++] = *p; }
    }
    out[k] = 0;
}

// 0 = einde, 1 = iets in o, 2 = niets (nog een keer), <0 = fout
int mc_read(Av *a, AvOut *o) {
    memset(o, 0, sizeof *o);
    if (a->state) {
        AVCodecContext *d = a->state == 1 ? a->vdec : a->adec;
        int r = d ? avcodec_receive_frame(d, a->frame) : AVERROR(EAGAIN);
        if (r >= 0) return (a->state == 1 ? give_video(a, o) : give_audio(a, o)) ? 1 : 2;
        if (a->draining) { if (a->state == 1 && a->adec) { a->state = 2; return 2; } return 0; }
        a->state = 0;
    }
    arm(a, 20);
    int r = av_read_frame(a->fmt, a->pkt);
    a->deadline = 0;
    if (r < 0) {
        if (r != AVERROR_EOF && !avio_feof(a->fmt->pb)) return r;
        a->draining = 1;
        if (a->vdec) avcodec_send_packet(a->vdec, NULL);
        if (a->adec) avcodec_send_packet(a->adec, NULL);
        if (!a->vdec && !a->adec) return 0;
        a->state = a->vdec ? 1 : 2;
        return 2;
    }
    rec_write(a, a->pkt);
    int i = a->pkt->stream_index;
    if (i == a->vi && a->vdec) { avcodec_send_packet(a->vdec, a->pkt); a->state = 1; }
    else if (i == a->ai && a->adec) { avcodec_send_packet(a->adec, a->pkt); a->state = 2; }
    else if (i == a->si && a->sdec) {
        AVSubtitle s; int got = 0;
        if (avcodec_decode_subtitle2(a->sdec, &s, &got, a->pkt) >= 0 && got) {
            a->sub[0] = 0;
            for (unsigned k = 0; k < s.num_rects; k++) if (s.rects[k]->ass) { int l = strlen(a->sub); if (l) a->sub[l++] = '\n'; clean_ass(s.rects[k]->ass, a->sub + l, sizeof a->sub - l); }
            o->kind = 3; o->pts = ts(a, i, a->pkt->pts); o->dur = a->pkt->duration > 0 ? a->pkt->duration * av_q2d(a->fmt->streams[i]->time_base) : 4; o->text = a->sub;
            avsubtitle_free(&s); av_packet_unref(a->pkt);
            return 1;
        }
    }
    av_packet_unref(a->pkt);
    return 2;
}

int mc_seek(Av *a, double t) {
    arm(a, 20);
    int64_t p = (int64_t)((t + a->start) * AV_TIME_BASE);
    int r = avformat_seek_file(a->fmt, -1, INT64_MIN, p, p, 0);
    if (r < 0) r = av_seek_frame(a->fmt, -1, p, AVSEEK_FLAG_ANY);
    a->deadline = 0;
    if (r < 0) return r;
    if (a->vdec) avcodec_flush_buffers(a->vdec);
    if (a->adec) avcodec_flush_buffers(a->adec);
    swr_free(&a->swr);
    a->state = 0; a->draining = 0;
    return 0;
}

// Eén beeld als RGBA, hooguit maxw breed. Geeft 1 bij succes; out moet maxw*maxw*4 groot zijn.
int mc_thumb(Av *a, int maxw, uint8_t *out, int *w, int *h) {
    if (!a->vdec) return 0;
    AvInfo i; mc_info(a, &i);
    if (i.duration > 20) mc_seek(a, i.duration * 0.15);
    for (int n = 0; n < 3000; n++) {
        AvOut o; int r = mc_read(a, &o);
        if (r <= 0) return 0;
        if (o.kind != 1) continue;
        double k = (double)maxw / (o.width > o.height ? o.width : o.height);
        *w = (int)(o.width * k) & ~1; *h = (int)(o.height * k) & ~1;
        struct SwsContext *s = sws_getContext(o.width, o.height, o.format ? AV_PIX_FMT_NV12 : AV_PIX_FMT_YUV420P, *w, *h, AV_PIX_FMT_RGBA, SWS_AREA, NULL, NULL, NULL);
        if (!s) return 0;
        uint8_t *d[4] = {out}; int l[4] = {*w * 4};
        sws_scale(s, (const uint8_t *const *)o.data, o.stride, 0, o.height, d, l);
        sws_freeContext(s);
        return 1;
    }
    return 0;
}

void mc_close(Av *a) {
    if (!a) return;
    mc_rec_stop(a);
    avcodec_free_context(&a->vdec); avcodec_free_context(&a->adec); avcodec_free_context(&a->sdec);
    if (a->fmt) avformat_close_input(&a->fmt);
    av_packet_free(&a->pkt); av_frame_free(&a->frame); av_frame_free(&a->sw); av_frame_free(&a->conv);
    sws_freeContext(a->sws); swr_free(&a->swr); free(a->abuf); free(a);
}

// Losse omzetter van samplefrequentie (voor Spotify, 44,1 kHz).
SwrContext *mc_rs_new(int in, int out) {
    AVChannelLayout st = AV_CHANNEL_LAYOUT_STEREO; SwrContext *s = NULL;
    if (swr_alloc_set_opts2(&s, &st, AV_SAMPLE_FMT_FLT, out, &st, AV_SAMPLE_FMT_FLT, in, 0, NULL) < 0 || swr_init(s) < 0) return NULL;
    return s;
}
int mc_rs_run(SwrContext *s, const float *in, int n, float *out, int cap) {
    const uint8_t *i[1] = {(const uint8_t *)in}; uint8_t *o[1] = {(uint8_t *)out};
    return swr_convert(s, o, cap, i, n);
}
