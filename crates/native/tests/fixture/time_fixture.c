/* The time fixture (docs/DECISIONS.md entry 101): Bionic's struct tm, declared here by hand, filled by the
 * shim, and read back field by field.
 *
 * The struct is declared by hand for the reason the pthread fixture gives: this file is compiled with the
 * host's headers, whose struct tm is glibc's, so using it would prove nothing about Bionic's layout. These
 * are the fields bionic/libc/include/time.h gives at android-14.0.0_r1 - nine ints, then a long int
 * tm_gmtoff, then a const char* tm_zone - and the object reads its answers at those offsets.
 *
 * The numbers this file returns are its own: its sizeof this struct, the host's sizeof(struct tm) as the
 * compiler it was built with reports it, the fields the shim filled for a fixed time_t, and the seconds a
 * struct goes back to through timegm.
 */

typedef long bionic_time_t;

typedef struct {
  int tm_sec;
  int tm_min;
  int tm_hour;
  int tm_mday;
  int tm_mon;
  int tm_year;
  int tm_wday;
  int tm_yday;
  int tm_isdst;
  long int tm_gmtoff;
  const char *tm_zone;
} bionic_tm;

/* The imports are named with __asm__ so the C identifiers can differ from the symbols: the host's own <time.h>
 * declares gmtime_r and friends with glibc's struct tm, and these are the same names bound to Bionic's struct. */
extern bionic_tm *bionic_gmtime_r(const bionic_time_t *, bionic_tm *) __asm__("gmtime_r");
extern bionic_tm *bionic_localtime_r(const bionic_time_t *, bionic_tm *) __asm__("localtime_r");
extern bionic_time_t bionic_timegm(bionic_tm *) __asm__("timegm");
extern bionic_time_t bionic_mktime(bionic_tm *) __asm__("mktime");

/* The host's own header, for its sizeof(struct tm) and nothing else. */
#include <time.h>

static bionic_tm g_epoch;
static bionic_tm g_local;

/* The fields as this file reads them back out of the struct the shim wrote, in the header's order, so the
 * probe reads the object's memory rather than the shim's word for it. */
long fixture_epoch_fields[11];
long fixture_local_fields[11];

static void record(const bionic_tm *tm, long *into) {
  into[0] = tm->tm_sec;
  into[1] = tm->tm_min;
  into[2] = tm->tm_hour;
  into[3] = tm->tm_mday;
  into[4] = tm->tm_mon;
  into[5] = tm->tm_year;
  into[6] = tm->tm_wday;
  into[7] = tm->tm_yday;
  into[8] = tm->tm_isdst;
  into[9] = tm->tm_gmtoff;
  into[10] = (long)tm->tm_zone;
}

long fixture_tm_size(void) { return (long)sizeof(bionic_tm); }
long fixture_host_tm_size(void) { return (long)sizeof(struct tm); }

/* gmtime_r at the epoch, 1970-01-01T00:00:00Z. Returns 1 when the shim answered with a non-null struct. */
long fixture_epoch(void) {
  bionic_time_t t = 0;
  bionic_tm *answer = bionic_gmtime_r(&t, &g_epoch);
  if (answer == 0) {
    return 0;
  }
  record(&g_epoch, fixture_epoch_fields);
  return 1;
}

/* localtime_r at the same instant. The fields depend on the timezone database this host carries and on TZ,
 * so the probe prints them and does not compare them with a device. */
long fixture_local(void) {
  bionic_time_t t = 0;
  bionic_tm *answer = bionic_localtime_r(&t, &g_local);
  if (answer == 0) {
    return 0;
  }
  record(&g_local, fixture_local_fields);
  return 1;
}

/* 1970-01-01T00:00:00 local time through mktime. The answer is minus this host's offset at that instant, which
 * depends on the timezone data and TZ the host carries, so the probe prints it and does not compare it with a
 * device. */
long fixture_mktime(void) {
  bionic_tm tm;
  tm.tm_sec = 0;
  tm.tm_min = 0;
  tm.tm_hour = 0;
  tm.tm_mday = 1;
  tm.tm_mon = 0;
  tm.tm_year = 70;
  tm.tm_wday = 0;
  tm.tm_yday = 0;
  tm.tm_isdst = -1;
  tm.tm_gmtoff = 0;
  tm.tm_zone = 0;
  return (long)bionic_mktime(&tm);
}

/* 2001-07-01T00:00:00Z through timegm, then back through gmtime_r: the seconds are the fixture's own number
 * and the second read is what says the struct survived the round trip. */
long fixture_roundtrip(void) {
  bionic_tm tm;
  tm.tm_sec = 0;
  tm.tm_min = 0;
  tm.tm_hour = 0;
  tm.tm_mday = 1;
  tm.tm_mon = 6;
  tm.tm_year = 101;
  tm.tm_wday = 0;
  tm.tm_yday = 0;
  tm.tm_isdst = 0;
  tm.tm_gmtoff = 0;
  tm.tm_zone = 0;
  bionic_time_t seconds = bionic_timegm(&tm);
  if (seconds < 0) {
    return seconds;
  }
  if (bionic_gmtime_r(&seconds, &g_epoch) == 0) {
    return -2;
  }
  record(&g_epoch, fixture_epoch_fields);
  return seconds;
}
