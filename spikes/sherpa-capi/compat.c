/*
 * W4 sherpa-onnx C-library compatibility smoke test.
 *
 *   compat <bench/configs/NAME.json>      (run from the bench/ folder)
 *
 * Reads the SAME shared config file as bench/tools/compat_py.py, runs the SAME
 * decode procedure through the sherpa-onnx C API, and prints one JSON object:
 * library version, the identity of the PCM fed to the engine (FNV-1a 64 of the
 * float32 samples), and the results per reference clip. The engine's own
 * effective configuration is printed to stderr by sherpa-onnx (debug = 1) and
 * compared by compare.py.
 *
 * Compatibility test only: it says nothing about recognition accuracy.
 */
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cJSON.h"
#include "sherpa-onnx/c-api/c-api.h"

/* ------------------------------------------------------------------ helpers */

static cJSON *get(const cJSON *o, const char *k) {
  cJSON *v = cJSON_GetObjectItemCaseSensitive(o, k);
  if (!v) {
    fprintf(stderr, "config: missing key \"%s\"\n", k);
    exit(2);
  }
  return v;
}
static const char *str(const cJSON *o, const char *k) { return get(o, k)->valuestring; }
static double num(const cJSON *o, const char *k) { return get(o, k)->valuedouble; }
static const char *file_path(const cJSON *cfg, const char *k) { return str(get(get(cfg, "files"), k), "path"); }

static char *slurp(const char *path) {
  FILE *f = fopen(path, "rb");
  if (!f) { perror(path); exit(2); }
  fseek(f, 0, SEEK_END);
  long n = ftell(f);
  fseek(f, 0, SEEK_SET);
  char *buf = malloc((size_t)n + 1);
  if (fread(buf, 1, (size_t)n, f) != (size_t)n) { perror(path); exit(2); }
  buf[n] = 0;
  fclose(f);
  return buf;
}

/* FNV-1a 64 over the float32 sample bytes (little-endian): identity of the PCM. */
static uint64_t fnv1a64(const float *samples, int32_t n) {
  const unsigned char *p = (const unsigned char *)samples;
  uint64_t h = 1469598103934665603ULL;
  for (size_t i = 0; i < (size_t)n * sizeof(float); i++) { h ^= p[i]; h *= 1099511628211ULL; }
  return h;
}

static void json_string(const char *s) {
  putchar('"');
  for (; s && *s; s++) {
    unsigned char c = (unsigned char)*s;
    if (c == '"' || c == '\\') printf("\\%c", c);
    else if (c < 0x20) printf("\\u%04x", c);
    else putchar(c);
  }
  putchar('"');
}

static void print_tokens_and_times(const char *const *tokens, const float *times, int32_t count) {
  printf("\"tokens\":[");
  for (int32_t i = 0; i < count; i++) { if (i) putchar(','); json_string(tokens[i]); }
  printf("],\"timestamps\":[");
  for (int32_t i = 0; times && i < count; i++) printf("%s\"%.4f\"", i ? "," : "", times[i]);
  printf("]");
}

/* ------------------------------------------------------------------ ASR */

static void print_asr_segment(int *first, const SherpaOnnxOnlineRecognizerResult *r, const char *where) {
  if (!r->text || !r->text[0]) return;
  printf("%s{\"at\":\"%s\",\"text\":", *first ? "" : ",", where);
  json_string(r->text);
  putchar(',');
  print_tokens_and_times(r->tokens_arr, r->timestamps, r->count);
  putchar('}');
  *first = 0;
}

static void run_asr(const cJSON *cfg, const SherpaOnnxWave *w) {
  SherpaOnnxOnlineRecognizerConfig c;
  memset(&c, 0, sizeof(c));
  const cJSON *feat = get(cfg, "feature"), *dec = get(cfg, "decoding"), *ep = get(cfg, "endpoint"),
              *rt = get(cfg, "runtime"), *st = get(cfg, "stream");
  c.feat_config.sample_rate = (int32_t)num(feat, "sample_rate");
  c.feat_config.feature_dim = (int32_t)num(feat, "feature_dim");
  if (strcmp(str(cfg, "kind"), "online_transducer") == 0) {
    c.model_config.transducer.encoder = file_path(cfg, "encoder");
    c.model_config.transducer.decoder = file_path(cfg, "decoder");
    c.model_config.transducer.joiner = file_path(cfg, "joiner");
  } else {
    c.model_config.nemo_ctc.model = file_path(cfg, "model");
  }
  c.model_config.tokens = file_path(cfg, "tokens");
  c.model_config.num_threads = (int32_t)num(rt, "num_threads");
  c.model_config.provider = str(rt, "provider");
  c.model_config.debug = (int32_t)num(rt, "debug");
  c.model_config.modeling_unit = str(dec, "modeling_unit");
  c.decoding_method = str(dec, "method");
  c.max_active_paths = (int32_t)num(dec, "max_active_paths");
  c.hotwords_score = (float)num(dec, "hotwords_score");
  c.blank_penalty = (float)num(dec, "blank_penalty");
  c.enable_endpoint = (int32_t)num(ep, "enable");
  c.rule1_min_trailing_silence = (float)num(ep, "rule1_min_trailing_silence");
  c.rule2_min_trailing_silence = (float)num(ep, "rule2_min_trailing_silence");
  c.rule3_min_utterance_length = (float)num(ep, "rule3_min_utterance_length");

  const SherpaOnnxOnlineRecognizer *rec = SherpaOnnxCreateOnlineRecognizer(&c);
  if (!rec) { fprintf(stderr, "failed to create recognizer\n"); exit(3); }
  const SherpaOnnxOnlineStream *s = SherpaOnnxCreateOnlineStream(rec);
  int32_t sr = w->sample_rate, chunk = sr * (int32_t)num(st, "chunk_ms") / 1000;
  int first = 1;
  printf("\"segments\":[");
  for (int32_t i = 0; i < w->num_samples; i += chunk) {
    int32_t m = w->num_samples - i < chunk ? w->num_samples - i : chunk;
    SherpaOnnxOnlineStreamAcceptWaveform(s, sr, w->samples + i, m);
    while (SherpaOnnxIsOnlineStreamReady(rec, s)) SherpaOnnxDecodeOnlineStream(rec, s);
    if (c.enable_endpoint && SherpaOnnxOnlineStreamIsEndpoint(rec, s)) {
      const SherpaOnnxOnlineRecognizerResult *r = SherpaOnnxGetOnlineStreamResult(rec, s);
      print_asr_segment(&first, r, "endpoint");
      SherpaOnnxDestroyOnlineRecognizerResult(r);
      SherpaOnnxOnlineStreamReset(rec, s);
    }
  }
  int32_t tail_n = sr * (int32_t)num(st, "tail_padding_ms") / 1000;
  float *tail = calloc((size_t)tail_n, sizeof(float));
  SherpaOnnxOnlineStreamAcceptWaveform(s, sr, tail, tail_n);
  free(tail);
  SherpaOnnxOnlineStreamInputFinished(s);
  while (SherpaOnnxIsOnlineStreamReady(rec, s)) SherpaOnnxDecodeOnlineStream(rec, s);
  const SherpaOnnxOnlineRecognizerResult *r = SherpaOnnxGetOnlineStreamResult(rec, s);
  print_asr_segment(&first, r, "final");
  SherpaOnnxDestroyOnlineRecognizerResult(r);
  printf("]");
  SherpaOnnxDestroyOnlineStream(s);
  SherpaOnnxDestroyOnlineRecognizer(rec);
}

/* ------------------------------------------------------- offline ASR (W4 addendum) */

/* Non-streaming recognizers: NeMo CTC (Parakeet TDT-CTC, CTC branch) and Moonshine v2
 * (encoder + merged decoder). The whole clip is decoded at once. */
static void run_offline(const cJSON *cfg, const SherpaOnnxWave *w) {
  SherpaOnnxOfflineRecognizerConfig c;
  memset(&c, 0, sizeof(c));
  const cJSON *feat = get(cfg, "feature"), *dec = get(cfg, "decoding"), *rt = get(cfg, "runtime");
  c.feat_config.sample_rate = (int32_t)num(feat, "sample_rate");
  c.feat_config.feature_dim = (int32_t)num(feat, "feature_dim");
  const char *kind = str(cfg, "kind");
  if (strcmp(kind, "offline_nemo_ctc") == 0) {
    c.model_config.nemo_ctc.model = file_path(cfg, "model");
  } else if (strcmp(kind, "offline_moonshine_v2") == 0) {
    c.model_config.moonshine.encoder = file_path(cfg, "encoder");
    c.model_config.moonshine.merged_decoder = file_path(cfg, "merged_decoder");
  } else {
    fprintf(stderr, "unknown offline kind %s\n", kind);
    exit(2);
  }
  c.model_config.tokens = file_path(cfg, "tokens");
  c.model_config.num_threads = (int32_t)num(rt, "num_threads");
  c.model_config.provider = str(rt, "provider");
  c.model_config.debug = (int32_t)num(rt, "debug");
  c.model_config.modeling_unit = str(dec, "modeling_unit");
  c.decoding_method = str(dec, "method");
  c.max_active_paths = (int32_t)num(dec, "max_active_paths");
  c.hotwords_score = (float)num(dec, "hotwords_score");
  c.blank_penalty = (float)num(dec, "blank_penalty");

  const SherpaOnnxOfflineRecognizer *rec = SherpaOnnxCreateOfflineRecognizer(&c);
  if (!rec) { fprintf(stderr, "failed to create offline recognizer\n"); exit(3); }
  const SherpaOnnxOfflineStream *s = SherpaOnnxCreateOfflineStream(rec);
  SherpaOnnxAcceptWaveformOffline(s, w->sample_rate, w->samples, w->num_samples);
  SherpaOnnxDecodeOfflineStream(rec, s);
  const SherpaOnnxOfflineRecognizerResult *r = SherpaOnnxGetOfflineStreamResult(s);
  printf("\"segments\":[");
  if (r->text && r->text[0]) {
    printf("{\"at\":\"final\",\"text\":");
    json_string(r->text);
    putchar(',');
    print_tokens_and_times(r->tokens_arr, r->timestamps, r->count);
    putchar('}');
  }
  printf("],\"lang\":");
  json_string(r->lang ? r->lang : "");
  SherpaOnnxDestroyOfflineRecognizerResult(r);
  SherpaOnnxDestroyOfflineStream(s);
  SherpaOnnxDestroyOfflineRecognizer(rec);
}

/* ------------------------------------------------------------------ KWS */

static void run_kws(const cJSON *cfg, const SherpaOnnxWave *w) {
  SherpaOnnxKeywordSpotterConfig c;
  memset(&c, 0, sizeof(c));
  const cJSON *feat = get(cfg, "feature"), *k = get(cfg, "kws"), *rt = get(cfg, "runtime"), *st = get(cfg, "stream");
  c.feat_config.sample_rate = (int32_t)num(feat, "sample_rate");
  c.feat_config.feature_dim = (int32_t)num(feat, "feature_dim");
  c.model_config.transducer.encoder = file_path(cfg, "encoder");
  c.model_config.transducer.decoder = file_path(cfg, "decoder");
  c.model_config.transducer.joiner = file_path(cfg, "joiner");
  c.model_config.tokens = file_path(cfg, "tokens");
  c.model_config.num_threads = (int32_t)num(rt, "num_threads");
  c.model_config.provider = str(rt, "provider");
  c.model_config.debug = (int32_t)num(rt, "debug");
  c.max_active_paths = (int32_t)num(k, "max_active_paths");
  c.num_trailing_blanks = (int32_t)num(k, "num_trailing_blanks");
  c.keywords_score = (float)num(k, "keywords_score");
  c.keywords_threshold = (float)num(k, "keywords_threshold");
  c.keywords_file = file_path(cfg, "keywords");
  c.model_config.modeling_unit = str(k, "modeling_unit");

  const SherpaOnnxKeywordSpotter *kws = SherpaOnnxCreateKeywordSpotter(&c);
  if (!kws) { fprintf(stderr, "failed to create keyword spotter\n"); exit(3); }
  const SherpaOnnxOnlineStream *s = SherpaOnnxCreateKeywordStream(kws);
  int32_t sr = w->sample_rate, chunk = sr * (int32_t)num(st, "chunk_ms") / 1000;
  int first = 1, chunk_index = 0;
  printf("\"detections\":[");
#define DRAIN_KWS()                                                                          \
  while (SherpaOnnxIsKeywordStreamReady(kws, s)) {                                          \
    SherpaOnnxDecodeKeywordStream(kws, s);                                                  \
    const SherpaOnnxKeywordResult *r = SherpaOnnxGetKeywordResult(kws, s);                  \
    if (r->keyword && r->keyword[0]) {                                                      \
      printf("%s{\"chunk\":%d,\"keyword\":", first ? "" : ",", chunk_index);              \
      json_string(r->keyword);                                                              \
      putchar(',');                                                                         \
      print_tokens_and_times(r->tokens_arr, r->timestamps, r->count);                       \
      putchar('}');                                                                         \
      first = 0;                                                                            \
      SherpaOnnxResetKeywordStream(kws, s);                                                 \
    }                                                                                       \
    SherpaOnnxDestroyKeywordResult(r);                                                      \
  }
  for (int32_t i = 0; i < w->num_samples; i += chunk, chunk_index++) {
    int32_t m = w->num_samples - i < chunk ? w->num_samples - i : chunk;
    SherpaOnnxOnlineStreamAcceptWaveform(s, sr, w->samples + i, m);
    DRAIN_KWS();
  }
  int32_t tail_n = sr * (int32_t)num(st, "tail_padding_ms") / 1000;
  float *tail = calloc((size_t)tail_n, sizeof(float));
  SherpaOnnxOnlineStreamAcceptWaveform(s, sr, tail, tail_n);
  free(tail);
  SherpaOnnxOnlineStreamInputFinished(s);
  DRAIN_KWS();
  printf("]");
  SherpaOnnxDestroyOnlineStream(s);
  SherpaOnnxDestroyKeywordSpotter(kws);
}

/* ------------------------------------------------------------------ VAD */

static void run_vad(const cJSON *cfg, const SherpaOnnxWave *w) {
  SherpaOnnxVadModelConfig c;
  memset(&c, 0, sizeof(c));
  const cJSON *v = get(cfg, "vad"), *rt = get(cfg, "runtime"), *st = get(cfg, "stream");
  c.silero_vad.model = file_path(cfg, "model");
  c.silero_vad.threshold = (float)num(v, "threshold");
  c.silero_vad.min_silence_duration = (float)num(v, "min_silence_duration");
  c.silero_vad.min_speech_duration = (float)num(v, "min_speech_duration");
  c.silero_vad.window_size = (int32_t)num(v, "window_size");
  c.silero_vad.max_speech_duration = (float)num(v, "max_speech_duration");
  c.sample_rate = (int32_t)num(cfg, "sample_rate");
  c.num_threads = (int32_t)num(rt, "num_threads");
  c.provider = str(rt, "provider");
  c.debug = (int32_t)num(rt, "debug");

  const SherpaOnnxVoiceActivityDetector *vad =
      SherpaOnnxCreateVoiceActivityDetector(&c, (float)num(v, "buffer_size_seconds"));
  if (!vad) { fprintf(stderr, "failed to create VAD\n"); exit(3); }
  int32_t chunk = (int32_t)num(st, "chunk_samples");
  int first = 1;
  printf("\"segments\":[");
#define DRAIN_VAD()                                                                \
  while (!SherpaOnnxVoiceActivityDetectorEmpty(vad)) {                            \
    const SherpaOnnxSpeechSegment *seg = SherpaOnnxVoiceActivityDetectorFront(vad); \
    printf("%s{\"start\":%" PRId64 ",\"n\":%d}", first ? "" : ",", (int64_t)seg->start, seg->n); \
    first = 0;                                                                    \
    SherpaOnnxDestroySpeechSegment(seg);                                          \
    SherpaOnnxVoiceActivityDetectorPop(vad);                                      \
  }
  for (int32_t i = 0; i + chunk <= w->num_samples; i += chunk) {
    SherpaOnnxVoiceActivityDetectorAcceptWaveform(vad, w->samples + i, chunk);
    DRAIN_VAD();
  }
  SherpaOnnxVoiceActivityDetectorFlush(vad);
  DRAIN_VAD();
  printf("]");
  SherpaOnnxDestroyVoiceActivityDetector(vad);
}

/* ------------------------------------------------------------------ main */

int main(int argc, char **argv) {
  if (argc != 2) { fprintf(stderr, "usage: compat <config.json>\n"); return 2; }
  char *text = slurp(argv[1]);
  cJSON *cfg = cJSON_Parse(text);
  if (!cfg) { fprintf(stderr, "invalid JSON in %s\n", argv[1]); return 2; }
  const char *kind = str(cfg, "kind");

  printf("{\"side\":\"c\",\"candidate\":");
  json_string(str(cfg, "candidate"));
  printf(",\"sherpa_onnx_version\":");
  json_string(SherpaOnnxGetVersionStr());
  printf(",\"git_sha1\":");
  json_string(SherpaOnnxGetGitSha1());
  printf(",\"clips\":[");
  const cJSON *inputs = get(cfg, "inputs"), *in;
  int first = 1;
  cJSON_ArrayForEach(in, inputs) {
    const SherpaOnnxWave *w = SherpaOnnxReadWave(str(in, "path"));
    if (!w) { fprintf(stderr, "cannot read %s\n", str(in, "path")); return 2; }
    printf("%s{\"path\":", first ? "" : ",");
    json_string(str(in, "path"));
    printf(",\"sample_rate\":%d,\"num_samples\":%d,\"pcm_fnv1a64\":\"%016" PRIx64 "\",", w->sample_rate,
           w->num_samples, fnv1a64(w->samples, w->num_samples));
    if (strcmp(kind, "kws") == 0) run_kws(cfg, w);
    else if (strcmp(kind, "vad") == 0) run_vad(cfg, w);
    else if (strncmp(kind, "offline_", 8) == 0) run_offline(cfg, w);
    else run_asr(cfg, w);
    putchar('}');
    first = 0;
    SherpaOnnxFreeWave(w);
  }
  printf("]}\n");
  cJSON_Delete(cfg);
  free(text);
  return 0;
}
