/* anneal: filesystem, environment, check/prepare, dlopen and loop fixes for nvim-wasm's WASI libuv stub. */
#include <dirent.h>
#include <stdio.h>
extern char** environ;

typedef struct { char* name; int type; } wasi_dent;
typedef struct { wasi_dent* ents; int n; int next; } wasi_scan;

static int wasi_dent_type(unsigned char t) {
  switch (t) {
    case DT_DIR: return UV_DIRENT_DIR;
    case DT_REG: return UV_DIRENT_FILE;
    case DT_LNK: return UV_DIRENT_LINK;
    default: return UV_DIRENT_UNKNOWN;
  }
}

int uv_fs_scandir(uv_loop_t* loop, uv_fs_t* req, const char* path, int flags, uv_fs_cb cb) {
  UV__UNUSED(flags);
  wasi_fs_req_reset(req, loop, UV_FS_SCANDIR, path, cb);
  DIR* d = opendir(path);
  if (!d) {
    req->result = -errno;
  } else {
    wasi_scan* s = calloc(1, sizeof(*s));
    int cap = 16;
    s->ents = calloc(cap, sizeof(wasi_dent));
    struct dirent* e;
    while ((e = readdir(d)) != NULL) {
      if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
      if (s->n == cap) { cap *= 2; s->ents = realloc(s->ents, cap * sizeof(wasi_dent)); }
      s->ents[s->n].name = strdup(e->d_name);
      s->ents[s->n].type = wasi_dent_type(e->d_type);
      s->n++;
    }
    closedir(d);
    req->ptr = s;
    req->result = s->n;
  }
  if (cb) cb(req);
  return cb ? 0 : (int)req->result;
}

int uv_fs_scandir_next(uv_fs_t* req, uv_dirent_t* ent) {
  wasi_scan* s = req ? (wasi_scan*)req->ptr : NULL;
  if (!s || req->result < 0) return UV_EOF;
  if (s->next >= s->n) return UV_EOF;
  ent->name = s->ents[s->next].name;
  ent->type = (uv_dirent_type_t)s->ents[s->next].type;
  s->next++;
  return 0;
}

int uv_fs_opendir(uv_loop_t* loop, uv_fs_t* req, const char* path, uv_fs_cb cb) {
  wasi_fs_req_reset(req, loop, UV_FS_OPENDIR, path, cb);
  DIR* d = opendir(path);
  if (!d) {
    req->result = -errno;
  } else {
    uv_dir_t* dir = calloc(1, sizeof(*dir));
    dir->dir = d;
    req->ptr = dir;
    req->result = 0;
  }
  if (cb) cb(req);
  return cb ? 0 : (int)req->result;
}

int uv_fs_readdir(uv_loop_t* loop, uv_fs_t* req, uv_dir_t* dir, uv_fs_cb cb) {
  wasi_fs_req_reset(req, loop, UV_FS_READDIR, NULL, cb);
  req->ptr = dir;
  unsigned int n = 0;
  struct dirent* e;
  while (n < dir->nentries && (e = readdir((DIR*)dir->dir)) != NULL) {
    if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
    dir->dirents[n].name = strdup(e->d_name);
    dir->dirents[n].type = (uv_dirent_type_t)wasi_dent_type(e->d_type);
    n++;
  }
  req->result = n;
  if (cb) cb(req);
  return cb ? 0 : (int)req->result;
}

int uv_fs_closedir(uv_loop_t* loop, uv_fs_t* req, uv_dir_t* dir, uv_fs_cb cb) {
  wasi_fs_req_reset(req, loop, UV_FS_CLOSEDIR, NULL, cb);
  if (dir && dir->dir) closedir((DIR*)dir->dir);
  free(dir);
  req->result = 0;
  if (cb) cb(req);
  return cb ? 0 : (int)req->result;
}

int uv_fs_lstat(uv_loop_t* loop, uv_fs_t* req, const char* path, uv_fs_cb cb) {
  wasi_fs_req_reset(req, loop, UV_FS_LSTAT, path, cb);
  struct stat st;
  int rc = (path && *path) ? lstat(path, &st) : -1;
  if (rc == 0) { wasi_stat_to_uv(&st, &req->statbuf); req->ptr = &req->statbuf; req->result = 0; }
  else req->result = (path && *path) ? -errno : UV_ENOENT;
  if (cb) cb(req);
  return cb ? 0 : (int)req->result;
}

int uv_fs_readlink(uv_loop_t* loop, uv_fs_t* req, const char* path, uv_fs_cb cb) {
  wasi_fs_req_reset(req, loop, UV_FS_READLINK, path, cb);
  char* buf = malloc(PATH_MAX + 1);
  ssize_t n = readlink(path, buf, PATH_MAX);
  if (n < 0) { free(buf); req->result = -errno; }
  else { buf[n] = 0; req->ptr = buf; req->result = 0; }
  if (cb) cb(req);
  return cb ? 0 : (int)req->result;
}

/* Lexical realpath: the WASI filesystem here has no symlinks, so resolving ".", ".." and the cwd is enough. */
static char* wasi_realpath(const char* path) {
  char* out = malloc(PATH_MAX);
  char tmp[PATH_MAX];
  if (path[0] == '/') snprintf(tmp, sizeof tmp, "%s", path);
  else { char cwd[PATH_MAX]; if (!getcwd(cwd, sizeof cwd)) strcpy(cwd, "/"); snprintf(tmp, sizeof tmp, "%s/%s", cwd, path); }
  size_t len = 0; out[0] = 0;
  char* save = NULL;
  for (char* tok = strtok_r(tmp, "/", &save); tok; tok = strtok_r(NULL, "/", &save)) {
    if (!strcmp(tok, ".")) continue;
    if (!strcmp(tok, "..")) { while (len > 0 && out[len - 1] != '/') len--; if (len > 0) len--; out[len] = 0; continue; }
    out[len++] = '/'; strcpy(out + len, tok); len += strlen(tok);
  }
  if (len == 0) strcpy(out, "/");
  return out;
}

int uv_fs_realpath(uv_loop_t* loop, uv_fs_t* req, const char* path, uv_fs_cb cb) {
  wasi_fs_req_reset(req, loop, UV_FS_REALPATH, path, cb);
  struct stat st;
  char* rp = wasi_realpath(path);
  if (stat(rp, &st) != 0) { req->result = -errno; free(rp); }
  else { req->ptr = rp; req->result = 0; }
  if (cb) cb(req);
  return cb ? 0 : (int)req->result;
}

static int wasi_copy_out(const char* val, char* buffer, size_t* size) {
  size_t n = strlen(val);
  if (n + 1 > *size) { *size = n + 1; return UV_ENOBUFS; }
  memcpy(buffer, val, n + 1);
  *size = n;
  return 0;
}

int uv_cwd(char* buffer, size_t* size) {
  char cwd[PATH_MAX];
  if (!getcwd(cwd, sizeof cwd)) return -errno;
  return wasi_copy_out(cwd, buffer, size);
}
int uv_chdir(const char* dir) { return chdir(dir) == 0 ? 0 : -errno; }
int uv_exepath(char* buffer, size_t* size) { return wasi_copy_out("/nvim/bin/nvim", buffer, size); }
int uv_os_homedir(char* buffer, size_t* size) { const char* h = getenv("HOME"); return wasi_copy_out(h ? h : "/nvim/home", buffer, size); }
int uv_os_tmpdir(char* buffer, size_t* size) { const char* t = getenv("TMPDIR"); return wasi_copy_out(t ? t : "/tmp", buffer, size); }
int uv_os_gethostname(char* buffer, size_t* size) { return wasi_copy_out("anneal-wasm", buffer, size); }
int uv_os_getenv(const char* name, char* buffer, size_t* size) {
  const char* v = getenv(name);
  if (!v) return UV_ENOENT;
  return wasi_copy_out(v, buffer, size);
}
int uv_os_setenv(const char* name, const char* value) { return setenv(name, value, 1) == 0 ? 0 : -errno; }
int uv_os_unsetenv(const char* name) { return unsetenv(name) == 0 ? 0 : -errno; }
int uv_os_environ(uv_env_item_t** envitems, int* count) {
  int n = 0;
  for (char** e = environ; e && *e; e++) n++;
  uv_env_item_t* items = calloc(n ? n : 1, sizeof(*items));
  int k = 0;
  for (char** e = environ; e && *e; e++) {
    char* eq = strchr(*e, '=');
    if (!eq) continue;
    items[k].name = strndup(*e, eq - *e);
    items[k].value = strdup(eq + 1);
    k++;
  }
  *envitems = items; *count = k;
  return 0;
}
int uv_os_uname(uv_utsname_t* b) {
  strcpy(b->sysname, "Linux"); strcpy(b->release, "6.0-wasi"); strcpy(b->version, "wasi"); strcpy(b->machine, "wasm32");
  return 0;
}
uv_pid_t uv_os_getpid(void) { return 1; }
uv_pid_t uv_os_getppid(void) { return 0; }

/* check and prepare handles: run around the poll step of uv_run. */
#define WASI_MAX_HOOK 128
typedef struct { uv_handle_t* h; void (*cb)(uv_handle_t*); int active; } wasi_hook;
static wasi_hook wasi_prepares[WASI_MAX_HOOK];
static wasi_hook wasi_checks[WASI_MAX_HOOK];
static int wasi_hook_start(wasi_hook* tab, uv_handle_t* h, void (*cb)(uv_handle_t*)) {
  for (int i = 0; i < WASI_MAX_HOOK; i++) if (tab[i].active && tab[i].h == h) { tab[i].cb = cb; return 0; }
  for (int i = 0; i < WASI_MAX_HOOK; i++) if (!tab[i].active) { tab[i].h = h; tab[i].cb = cb; tab[i].active = 1; return 0; }
  return UV_ENOMEM;
}
static void wasi_hook_stop(wasi_hook* tab, uv_handle_t* h) {
  for (int i = 0; i < WASI_MAX_HOOK; i++) if (tab[i].h == h) tab[i].active = 0;
}
static int wasi_hook_run(wasi_hook* tab) {
  int did = 0;
  for (int i = 0; i < WASI_MAX_HOOK; i++) if (tab[i].active && tab[i].cb) { tab[i].cb(tab[i].h); did = 1; }
  return did;
}
int uv_prepare_init(uv_loop_t* l, uv_prepare_t* p) { memset(p, 0, sizeof(*p)); p->loop = l ? l : uv_default_loop(); p->type = UV_PREPARE; return 0; }
int uv_prepare_start(uv_prepare_t* p, uv_prepare_cb cb) { return wasi_hook_start(wasi_prepares, (uv_handle_t*)p, (void (*)(uv_handle_t*))cb); }
int uv_prepare_stop(uv_prepare_t* p) { wasi_hook_stop(wasi_prepares, (uv_handle_t*)p); return 0; }
int uv_check_init(uv_loop_t* l, uv_check_t* c) { memset(c, 0, sizeof(*c)); c->loop = l ? l : uv_default_loop(); c->type = UV_CHECK; return 0; }
int uv_check_start(uv_check_t* c, uv_check_cb cb) { return wasi_hook_start(wasi_checks, (uv_handle_t*)c, (void (*)(uv_handle_t*))cb); }
int uv_check_stop(uv_check_t* c) { wasi_hook_stop(wasi_checks, (uv_handle_t*)c); return 0; }
int uv_is_active(const uv_handle_t* h) { UV__UNUSED(h); return 0; }
int uv_is_closing(const uv_handle_t* h) { UV__UNUSED(h); return 0; }

/* Static "dynamic loading": tree-sitter parsers are linked into the binary; uv_dlopen("…/rust.so")
 * finds the language by file name and uv_dlsym returns its tree_sitter_<lang> function. */
typedef struct { const char* name; void* fn; } anneal_ts_entry;
extern const anneal_ts_entry anneal_ts_registry[] __attribute__((weak));
int uv_dlopen(const char* filename, uv_lib_t* lib) {
  memset(lib, 0, sizeof(*lib));
  const char* base = strrchr(filename, '/');
  base = base ? base + 1 : filename;
  if (&anneal_ts_registry[0] != NULL) {
    for (const anneal_ts_entry* e = anneal_ts_registry; e->name; e++) {
      size_t n = strlen(e->name);
      if (!strncmp(base, e->name, n) && !strcmp(base + n, ".so")) { lib->handle = (void*)e; return 0; }
    }
  }
  lib->errmsg = strdup("parser not linked into this build");
  return -1;
}
int uv_dlsym(uv_lib_t* lib, const char* name, void** ptr) {
  const anneal_ts_entry* e = (const anneal_ts_entry*)lib->handle;
  if (e && !strncmp(name, "tree_sitter_", 12) && !strcmp(name + 12, e->name)) { *ptr = e->fn; return 0; }
  *ptr = NULL;
  lib->errmsg = strdup("symbol not found");
  return -1;
}
const char* uv_dlerror(const uv_lib_t* lib) { return (lib && lib->errmsg) ? lib->errmsg : "dlopen unsupported"; }

/* stat("") names nothing on a real system; WASI's libc resolves it to the current folder, which made every unnamed
 * buffer look like a folder to netrw. */
int uv_fs_stat(uv_loop_t* loop, uv_fs_t* req, const char* path, uv_fs_cb cb) {
  wasi_fs_req_reset(req, loop, UV_FS_STAT, path, cb);
  struct stat st;
  if (!path || !*path) {
    req->result = UV_ENOENT;
  } else if (stat(path, &st) == 0) {
    wasi_stat_to_uv(&st, &req->statbuf);
    req->ptr = &req->statbuf;
    req->result = 0;
  } else {
    req->result = -errno;
  }
  if (cb) cb(req);
  return cb ? 0 : (int)req->result;
}
