// Exercise the reference's built-in stderr callback with length-delimited data.
#include <ghostty/vt.h>

int main(void) {
  const uint8_t scope[] = "vt-extra";
  const uint8_t message[] = "ab\0cd!";
  ghostty_sys_log_stderr(NULL, GHOSTTY_SYS_LOG_LEVEL_WARNING, scope, 2,
                         message, 5);
  ghostty_sys_log_stderr(NULL, GHOSTTY_SYS_LOG_LEVEL_INFO, scope, 0, message,
                         2);
  return 0;
}
