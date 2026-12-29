/* Made from crates/screen-core by its test `header`. Don't edit it. */

#ifndef SCREEN_CORE_H
#define SCREEN_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum ScreenPage
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  // Until the program on the Pi runs, and once the machine shuts down.
  SCREEN_PAGE_STARTUP,
  // Nothing heard for a while from a Pi whose program did run.
  SCREEN_PAGE_SILENT,
  // The Pi and the screen need the same version.
  SCREEN_PAGE_MISMATCH,
  SCREEN_PAGE_HOME,
  SCREEN_PAGE_RUNNING,
  SCREEN_PAGE_MORE,
  SCREEN_PAGE_PATTERNS,
  SCREEN_PAGE_SPEED,
  SCREEN_PAGE_TIMES,
  SCREEN_PAGE_CONNECT,
  SCREEN_PAGE_TIMER,
  // The last times that were taken by hand.
  SCREEN_PAGE_YOURS,
  // Where new times go.
  SCREEN_PAGE_SESSIONS,
  SCREEN_PAGE_HEALTH,
  // Comes up by itself after a while without a touch or a run.
  SCREEN_PAGE_IDLE,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenPage ScreenPage;
#else
typedef uint8_t ScreenPage;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

enum ScreenMode
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_MODE_BLOCKED,
  SCREEN_MODE_READY,
  SCREEN_MODE_READING,
  SCREEN_MODE_PLANNING,
  SCREEN_MODE_TURNING,
  SCREEN_MODE_CHECKING,
  SCREEN_MODE_DONE,
  SCREEN_MODE_FAILED,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenMode ScreenMode;
#else
typedef uint8_t ScreenMode;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

enum ScreenRing
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_RING_DARK,
  SCREEN_RING_BLUE,
  SCREEN_RING_PURPLE,
  SCREEN_RING_WHITE,
  SCREEN_RING_GREEN,
  SCREEN_RING_RED,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenRing ScreenRing;
#else
typedef uint8_t ScreenRing;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

enum ScreenTips
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_TIPS_CLAW,
  SCREEN_TIPS_CORNER,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenTips ScreenTips;
#else
typedef uint8_t ScreenTips;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

enum ScreenStep
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_STEP_WAITING,
  SCREEN_STEP_UNDER_WAY,
  SCREEN_STEP_DONE,
  SCREEN_STEP_TROUBLE,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenStep ScreenStep;
#else
typedef uint8_t ScreenStep;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

enum ScreenTimer
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_TIMER_READY,
  // A finger is down, but not for long enough.
  SCREEN_TIMER_RESTING,
  // The timer starts when the finger lifts.
  SCREEN_TIMER_ARMED,
  SCREEN_TIMER_SOLVING,
  SCREEN_TIMER_SOLVED,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenTimer ScreenTimer;
#else
typedef uint8_t ScreenTimer;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

enum ScreenHealth
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  // Neither good nor bad.
  SCREEN_HEALTH_PLAIN,
  SCREEN_HEALTH_GOOD,
  SCREEN_HEALTH_BAD,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenHealth ScreenHealth;
#else
typedef uint8_t ScreenHealth;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

enum ScreenGadget
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_GADGET_MAT,
  SCREEN_GADGET_SMART_CUBE,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenGadget ScreenGadget;
#else
typedef uint8_t ScreenGadget;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

// What can be tapped.
enum ScreenAct
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_ACT_OPEN_MORE,
  SCREEN_ACT_OPEN_PATTERNS,
  SCREEN_ACT_OPEN_SPEED,
  SCREEN_ACT_OPEN_TIMES,
  SCREEN_ACT_OPEN_CONNECT,
  SCREEN_ACT_BACK,
  SCREEN_ACT_SOLVE,
  SCREEN_ACT_SCRAMBLE,
  // An entry of the patterns.
  SCREEN_ACT_PATTERN,
  // An entry of the speeds.
  SCREEN_ACT_SPEED,
  SCREEN_ACT_STOP,
  // Closes the notice.
  SCREEN_ACT_DISMISS,
  SCREEN_ACT_OPEN_TIMER,
  SCREEN_ACT_OPEN_YOURS,
  SCREEN_ACT_OPEN_HEALTH,
  // A finger has come down where it starts the timer once it lifts.
  SCREEN_ACT_REST,
  SCREEN_ACT_RACE,
  // Deletes the time on the timer's page.
  SCREEN_ACT_DELETE_LAST,
  // An entry of the last times.
  SCREEN_ACT_DELETE,
  // Takes back the last deletion.
  SCREEN_ACT_UNDO,
  SCREEN_ACT_OPEN_SESSIONS,
  // An entry of the sessions.
  SCREEN_ACT_SESSION,
  // The notice about a mat or a smart cube.
  SCREEN_ACT_NEWS,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenAct ScreenAct;
#else
typedef uint8_t ScreenAct;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

enum ScreenList
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_LIST_PATTERNS,
  SCREEN_LIST_SPEEDS,
  SCREEN_LIST_SESSIONS,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenList ScreenList;
#else
typedef uint8_t ScreenList;
#endif // __STDC_VERSION__ >= 202311L
#endif // __cplusplus

// What the board does for an update. A function that is missing counts as one that fails. They are called
// from within the other functions of this library, so they must not call any of those.
typedef struct ScreenFlash {
  // Makes room for a program of this many bytes beside the present one, and drops what an earlier update
  // has left there. False if there is no room.
  bool (*begin)(uint32_t bytes);
  // Writes the bytes that follow the ones before.
  bool (*write)(const uint8_t *bytes, size_t len);
  // Reads the whole program back and checks it. If it is good, the next start is with it, on trial.
  bool (*finish)(void);
  void (*restart)(void);
  // The present program works, and stays.
  void (*confirm)(void);
  // The present program doesn't work. Restarts with the one before.
  void (*go_back)(void);
} ScreenFlash;

// A list to choose from. `count` is 0 while it isn't whole.
typedef struct ScreenListState {
  uint16_t revision;
  uint8_t count;
} ScreenListState;

// A part of a solve, as a bar.
typedef struct ScreenSplitRow {
  uint8_t name[13];
  uint8_t time[17];
  // Of the longest part, in percent. Looking comes before turning.
  uint8_t looking;
  uint8_t turning;
} ScreenSplitRow;

typedef struct ScreenHealthRow {
  ScreenHealth state;
  uint8_t name[25];
  uint8_t value[49];
} ScreenHealthRow;

// Everything on the pages. All text is UTF-8 and ends in a zero.
typedef struct ScreenLook {
  ScreenPage page;
  ScreenMode mode;
  ScreenRing ring;
  bool ring_blinks;
  // How bright the panel is to look, in percent. With 0 there is nothing to see, so nothing to draw.
  uint8_t light;
  bool mock;
  // Whether a choice can be made now.
  bool can_start;
  // A request has been without an answer for a moment.
  bool asking;
  uint8_t title[49];
  uint8_t detail[97];
  // Covers the page until it is dismissed.
  bool notice;
  uint8_t notice_message[97];
  uint8_t notice_fix[97];
  // Colors by place, as U, R, F, D, L, B from 0 on. Only with `has_cube`.
  uint8_t cube[54];
  bool has_cube;
  uint8_t steps_done;
  uint8_t steps;
  bool has_time;
  // Of the present run or the last one, in words. So are the two below.
  uint8_t time[25];
  uint8_t best[25];
  uint8_t average[25];
  bool has_best;
  uint32_t solves;
  ScreenTips tips;
  // The present entry of the speeds, or -1.
  int16_t speed;
  uint8_t speed_name[33];
  struct ScreenListState patterns;
  struct ScreenListState speeds;
  uint8_t address[97];
  // A new program for the screen is coming in.
  bool updating;
  uint8_t updated_percent;
  // Whether the startup page has its list. Without it the machine is shutting down.
  bool start_has_steps;
  // Power, Raspberry Pi, memory card, program, motors and cameras.
  ScreenStep start_steps[6];
  // How long each has been under way, or 0 while that isn't worth a word.
  uint16_t start_seconds[6];
  // The two texts are what happened, and what to do about it.
  bool start_trouble;
  uint8_t start_title[97];
  uint8_t start_text[97];
  ScreenTimer timer;
  uint8_t timer_digits[17];
  // The machine's time to compare with, and what kind of time that is. Both may be empty.
  uint8_t timer_machine[17];
  uint8_t timer_machine_name[25];
  // What there is to say about the last time, or about the next.
  uint8_t timer_words[97];
  // Why there can't be a race now, or nothing.
  uint8_t timer_why[97];
  // Where the time of the last solve went. `parts` says how many there are.
  struct ScreenSplitRow splits[8];
  uint8_t parts;
  bool can_delete;
  bool can_undo;
  // Where new times go, by name and by entry of the sessions. The entry is -1 if it isn't known.
  int16_t session;
  uint8_t session_name[33];
  struct ScreenListState sessions;
  // The last times that were taken by hand, newest first.
  struct ScreenListState yours;
  uint32_t your_solves;
  uint8_t your_last[25];
  uint8_t your_best[25];
  uint8_t your_average[25];
  // The averages and the best in one line, as far as there are any.
  uint8_t your_averages[97];
  // Whether the Pi has said how the machine is. The rest needs that.
  bool health_known;
  bool is_healthy;
  uint8_t health_words[97];
  struct ScreenHealthRow health[8];
  // A mat or a smart cube has come, or was lost. This goes by itself, and nothing waits for it.
  bool news;
  ScreenGadget news_about;
  uint8_t news_name[17];
  uint8_t news_text[33];
  // What is connected, while there is room on the page to say so.
  bool signs;
  uint8_t mats;
  bool has_smart_cube;
  // In percent, or -1 while it isn't known.
  int16_t cube_battery;
  bool cube_battery_low;
  // The time of day, or nothing if it isn't known.
  uint8_t idle_clock[9];
  // What is wrong with the machine, if it needs somebody.
  uint8_t idle_trouble[49];
} ScreenLook;

// A time that was taken by hand.
typedef struct ScreenSolve {
  uint8_t time[25];
  // The machine's time for the same scramble, or the case that was practiced, or nothing.
  uint8_t about[49];
} ScreenSolve;

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

// Begins afresh. `version` is the program's own, or NULL. `chip` is the chip's revision times 100, or 0
// where there is none to update. `now` is in milliseconds here and everywhere, and must not go back.
//
// # Safety
// `version` is NULL or points to text that ends in a zero.
void screen_start(uint64_t now,
                  const char *version,
                  uint16_t chip);

// Lets the Pi replace the program. Call it after `screen_start`. Without it every update is turned down.
// `on_trial` if the program runs for the first time after an update, and has yet to prove itself.
//
// # Safety
// `flash` is NULL or points to a `ScreenFlash`, with functions that can be called at any later time.
void screen_allow_updates(uint64_t now,
                          const struct ScreenFlash *flash,
                          bool on_trial);

// Call this at least ten times a second.
void screen_tick(uint64_t now);

// Takes bytes from the Pi, in pieces of any size.
//
// # Safety
// `bytes` points to `len` readable bytes, or `len` is 0.
void screen_receive(uint64_t now, const uint8_t *bytes, size_t len);

// Moves bytes for the Pi into `into`, at most `len`, and returns how many. Call it after each of the others
// until it returns 0.
//
// # Safety
// `into` points to `len` bytes that can be written and hold some value already, or `len` is 0.
size_t screen_send(uint8_t *into,
                   size_t len);

// A finger came down. If this returns false, the pages must not hear of this touch.
bool screen_press(uint64_t now);

// The finger lifted. Call it before the pages hear of it.
void screen_lift(uint64_t now);

// The finger is gone without having lifted.
void screen_lose_finger(void);

// Something was tapped. `act` is a `ScreenAct`. For an entry of a list, `revision` and `index` say which one
// was drawn there, and otherwise they are 0.
void screen_act(uint64_t now,
                uint8_t act,
                uint16_t revision,
                uint8_t index);

// Fills in what the pages show.
//
// # Safety
// `look` is NULL or points to a `Look` that can be written.
void screen_look(uint64_t now, struct ScreenLook *look);

// Writes the name of an entry into `name`, with a zero at the end. `list` is a `ScreenList`. Returns false
// if there is no such entry.
//
// # Safety
// `name` points to `len` bytes that can be written and hold some value already, or `len` is 0.
bool screen_entry(uint8_t list,
                  uint8_t index,
                  uint8_t *name,
                  size_t len);

// Fills in one of the last times that were taken by hand. Returns false if there is no such entry.
//
// # Safety
// `row` is NULL or points to a `SolveRow` that can be written.
bool screen_solve(uint8_t index, struct ScreenSolve *row);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* SCREEN_CORE_H */
