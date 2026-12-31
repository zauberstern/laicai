/* What a disk may lose when the power goes: whatever was written and not yet
 * synced. Put in front of a program with LD_PRELOAD, this writes down each
 * write to a file in $POWER_DIR, and strikes it out once the file is synced.
 * power.py then kills the program and takes away some of what is left.
 * $SLOW_US makes every sync take that much longer.
 *
 *   cc -shared -fPIC -O2 -o power.so power.c -ldl
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>

typedef ssize_t (*writes)(int, const void *, size_t);
typedef ssize_t (*writes_at)(int, const void *, size_t, off_t);
typedef int (*syncs)(int);

static writes real_write(void) {
  static writes it;
  if (!it) it = (writes)dlsym(RTLD_NEXT, "write");
  return it;
}

/* Where the unsynced writes to the file behind `fd` are written down. */
static int pending(int fd, struct stat *file, char *path, size_t size) {
  const char *dir = getenv("POWER_DIR");
  if (!dir || fstat(fd, file) || !S_ISREG(file->st_mode)) return 0;
  snprintf(path, size, "%s/%llu", dir, (unsigned long long)file->st_ino);
  return 1;
}

static void write_down(int fd, off_t at, size_t len) {
  struct stat file;
  char path[4096];
  int was = errno;
  if (pending(fd, &file, path, sizeof path)) {
    if (at < 0) at = fcntl(fd, F_GETFL) & O_APPEND ? file.st_size : lseek(fd, 0, SEEK_CUR);
    long long line[2] = {at, (long long)len};
    int to = open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (to < 0 || real_write()(to, line, sizeof line) != sizeof line) abort();
    close(to);
  }
  errno = was;
}

ssize_t write(int fd, const void *bytes, size_t len) {
  write_down(fd, -1, len);
  return real_write()(fd, bytes, len);
}

ssize_t pwrite64(int fd, const void *bytes, size_t len, off_t at) {
  static writes_at it;
  if (!it) it = (writes_at)dlsym(RTLD_NEXT, "pwrite64");
  write_down(fd, at, len);
  return it(fd, bytes, len, at);
}

static int synced(int fd, syncs it) {
  const char *slow = getenv("SLOW_US");
  struct stat file;
  char path[4096];
  /* The wait comes first: a power cut in it finds nothing synced. */
  if (slow && atoi(slow)) usleep((useconds_t)atoi(slow));
  int said = it(fd), was = errno;
  if (!said && pending(fd, &file, path, sizeof path)) unlink(path);
  errno = was;
  return said;
}

int fdatasync(int fd) {
  static syncs it;
  if (!it) it = (syncs)dlsym(RTLD_NEXT, "fdatasync");
  return synced(fd, it);
}

int fsync(int fd) {
  static syncs it;
  if (!it) it = (syncs)dlsym(RTLD_NEXT, "fsync");
  return synced(fd, it);
}
