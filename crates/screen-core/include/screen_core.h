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
  // Speed, how the machine is, and its web address.
  SCREEN_PAGE_SETTINGS,
  // The network that the machine is in, or its own.
  SCREEN_PAGE_WIFI,
  // Where to stop solving.
  SCREEN_PAGE_PART,
  SCREEN_PAGE_PRACTICE,
  // The cases of a kind.
  SCREEN_PAGE_PICK,
  SCREEN_PAGE_TIMER,
  // The times of the chosen session, and the other sessions.
  SCREEN_PAGE_TIMES,
  SCREEN_PAGE_PLAY,
  SCREEN_PAGE_PATTERNS,
  // The library of famous solves.
  SCREEN_PAGE_FAMOUS,
  // What the machine has just shown.
  SCREEN_PAGE_SHOWN,
  // A person against a solve of the library.
  SCREEN_PAGE_BEAT,
  // A person against the machine.
  SCREEN_PAGE_RACE,
  // The machine copies a smart cube.
  SCREEN_PAGE_PUPPET,
  // The machine repeats a solve that somebody did with a smart cube.
  SCREEN_PAGE_YOURSELF,
  // Two people, a cube each, the same scramble.
  SCREEN_PAGE_DUEL,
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

// Where a page is. The strip at the left edge leads to each of these.
enum ScreenPlace
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  // It covers everything, the strip included.
  SCREEN_PLACE_NOWHERE,
  SCREEN_PLACE_HOME,
  SCREEN_PLACE_PRACTICE,
  SCREEN_PLACE_TIMER,
  SCREEN_PLACE_PLAY,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenPlace ScreenPlace;
#else
typedef uint8_t ScreenPlace;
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

enum ScreenWord
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  // There is none.
  SCREEN_WORD_NOTHING,
  // Why something didn't work.
  SCREEN_WORD_REFUSAL,
  SCREEN_WORD_MAT,
  SCREEN_WORD_SMART_CUBE,
  // The machine's own Wi-Fi is open.
  SCREEN_WORD_WIFI,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenWord ScreenWord;
#else
typedef uint8_t ScreenWord;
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

// What the buttons of a duel do.
enum ScreenDuel
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  // There is none yet.
  SCREEN_DUEL_BEGIN,
  // The machine turns for it.
  SCREEN_DUEL_TURNING,
  SCREEN_DUEL_SECOND_CUBE,
  // The clocks are the two players' own.
  SCREEN_DUEL_READY,
  // At least one of them runs.
  SCREEN_DUEL_RUNNING,
  // This round is over.
  SCREEN_DUEL_AGAIN,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenDuel ScreenDuel;
#else
typedef uint8_t ScreenDuel;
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

// What the main button of a race does.
enum ScreenRace
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_RACE_RACE,
  SCREEN_RACE_AGAIN,
  SCREEN_RACE_NEW_SCRAMBLE,
  SCREEN_RACE_OTHER_CUBE,
};
#ifndef __cplusplus
#if __STDC_VERSION__ >= 202311L
typedef enum ScreenRace ScreenRace;
#else
typedef uint8_t ScreenRace;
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

// What can be tapped.
enum ScreenAct
#if defined(__cplusplus) || __STDC_VERSION__ >= 202311L
  : uint8_t
#endif // defined(__cplusplus) || __STDC_VERSION__ >= 202311L
 {
  SCREEN_ACT_GO_HOME,
  SCREEN_ACT_GO_PRACTICE,
  SCREEN_ACT_GO_TIMER,
  SCREEN_ACT_GO_PLAY,
  SCREEN_ACT_OPEN_SETTINGS,
  SCREEN_ACT_OPEN_WIFI,
  SCREEN_ACT_OPEN_PART,
  SCREEN_ACT_OPEN_PICK,
  SCREEN_ACT_OPEN_TIMES,
  SCREEN_ACT_OPEN_PATTERNS,
  SCREEN_ACT_OPEN_FAMOUS,
  SCREEN_ACT_OPEN_RACE,
  SCREEN_ACT_OPEN_PUPPET,
  SCREEN_ACT_OPEN_YOURSELF,
  SCREEN_ACT_OPEN_DUEL,
  // An entry of the times that has its turns.
  SCREEN_ACT_OPEN_TIME,
  SCREEN_ACT_SOLVE,
  SCREEN_ACT_SCRAMBLE,
  // An entry of the patterns.
  SCREEN_ACT_PATTERN,
  // An entry of the speeds.
  SCREEN_ACT_SPEED,
  SCREEN_ACT_STOP,
  // The message at the bottom.
  SCREEN_ACT_WORD,
  // A finger has come down where it starts the timer once it lifts.
  SCREEN_ACT_REST,
  SCREEN_ACT_RACE,
  // How fast the machine goes in a race, by its place on the page.
  SCREEN_ACT_LEVEL,
  // One cube or two.
  SCREEN_ACT_CUBES,
  SCREEN_ACT_OTHER_CUBE,
  SCREEN_ACT_SKIP,
  SCREEN_ACT_PUPPET,
  // The next round of a duel.
  SCREEN_ACT_DUEL,
  SCREEN_ACT_SECOND_CUBE,
  SCREEN_ACT_LEAVE_DUEL,
  // An entry of the times.
  SCREEN_ACT_DELETE,
  // Takes back the last deletion.
  SCREEN_ACT_UNDO,
  // An entry of the sessions.
  SCREEN_ACT_SESSION,
  SCREEN_ACT_NEW_SESSION,
  // What was used last.
  SCREEN_ACT_AGAIN,
  // Where to stop, by its place on the page.
  SCREEN_ACT_STAGE,
  // What to practice, by its place on the page.
  SCREEN_ACT_SET,
  SCREEN_ACT_NEXT_CASE,
  // Says which case it is, or no longer.
  SCREEN_ACT_WHICH,
  // An entry of the cases.
  SCREEN_ACT_CASE,
  SCREEN_ACT_CLEAR_CASES,
  // Opens the machine's own Wi-Fi.
  SCREEN_ACT_USE_OWN_NET,
  // How to look at the library, by its place on the page.
  SCREEN_ACT_WAY,
  // An entry of the groups.
  SCREEN_ACT_GROUP,
  // An entry of the solves.
  SCREEN_ACT_FAMOUS_SOLVE,
  // Says how to add one.
  SCREEN_ACT_ADD_SOLVE,
  // Shows where the results are from, in place of the chosen solve.
  SCREEN_ACT_NOTICE,
  SCREEN_ACT_SURPRISE,
  SCREEN_ACT_WATCH,
  SCREEN_ACT_SLOW,
  // Twice as fast.
  SCREEN_ACT_FAST,
  SCREEN_ACT_BEAT,
  // Shows the same once more.
  SCREEN_ACT_REPEAT,
  // The machine's way instead of the person's, or the other way round, or another surprise.
  SCREEN_ACT_OTHER,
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
  SCREEN_LIST_TIMES,
  SCREEN_LIST_CASES,
  SCREEN_LIST_GROUPS,
  SCREEN_LIST_SOLVES,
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

// A list, without its rows. `chosen` is the place of the present one, or -1.
typedef struct ScreenListState {
  bool is_known;
  uint16_t revision;
  uint16_t count;
  int32_t chosen;
} ScreenListState;
#define ScreenListState_NONE (ScreenListState){ .is_known = false, .revision = 0, .count = 0, .chosen = -1 }

// One player.
typedef struct ScreenDuelLook {
  uint8_t name[33];
  uint8_t time[18];
  // What to do, or what measures this side.
  uint8_t hint[33];
  ScreenTimer clock;
  bool has_won;
} ScreenDuelLook;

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
  ScreenPlace place;
  // Not the first page of its place.
  bool is_inside;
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
  // A message at the bottom of the page, which goes by itself. `word_about` says what it is about.
  uint8_t word[194];
  ScreenWord word_about;
  // There as long as the page is, if there is no message.
  uint8_t aside[65];
  bool aside_is_new;
  // Large, instead of the time of a run, and what stands below it.
  uint8_t big_word[9];
  uint8_t under[65];
  // Colors by place, as U, R, F, D, L, B from 0 on. Only with `has_cube`.
  uint8_t cube[54];
  bool has_cube;
  // By how many degrees each side still has to turn clockwise, until the cube looks like that. In the same order.
  int16_t behind[6];
  uint8_t steps_done;
  uint8_t steps;
  bool has_time;
  // Of the present run or the last one, in words. So is the machine's best.
  uint8_t time[25];
  uint8_t best[25];
  bool has_best;
  ScreenTips tips;
  struct ScreenListState patterns;
  struct ScreenListState speeds;
  struct ScreenListState sessions;
  struct ScreenListState times;
  struct ScreenListState cases;
  struct ScreenListState groups;
  struct ScreenListState solves;
  // Changes whenever a row does, so that the pages ask for them again.
  uint32_t rows;
  uint8_t address[97];
  ScreenDuel duel;
  // Such as `2 : 1`.
  uint8_t duel_score[17];
  uint8_t duel_words[145];
  // Once both are done.
  uint8_t duel_scramble[97];
  struct ScreenDuelLook duelists[2];
  // The solve that the machine can repeat. Its bars are in `splits`.
  bool has_yourself;
  uint8_t yourself_time[18];
  uint8_t yourself_words[49];
  // Why it took the machine longer.
  uint8_t yourself_took[97];
  bool has_wifi;
  // Its own network is open, so the address leads nowhere for whoever isn't in it.
  bool own_net_open;
  bool can_open_own_net;
  // It has an address, so its page can be opened from another device.
  bool is_reachable;
  uint8_t wifi_title[65];
  uint8_t wifi_text[145];
  // Why the latest try didn't work.
  uint8_t wifi_failed[97];
  uint8_t own_net[33];
  uint8_t own_password[64];
  // The text of a QR code that lets a phone join.
  uint8_t own_code[161];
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
  uint8_t timer_digits[18];
  // How far the machine is by now in a race, in thousandths, and what stands above that.
  bool has_bar;
  uint16_t bar;
  uint8_t bar_words[97];
  // The time of each level, and the chosen one by its place on the page.
  uint8_t levels[4][17];
  uint8_t level;
  bool two_cubes;
  ScreenRace race;
  uint8_t race_words[97];
  uint8_t race_hint[49];
  // The next race can begin, even while the machine still finishes its cube.
  bool can_race;
  // The machine turns beside this page.
  bool turns_beside;
  // The last races, oldest first.
  uint8_t races;
  bool won[10];
  uint8_t won_text[33];
  bool can_skip;
  // A smart cube runs the clock, or will with its first turn.
  bool stops_by_itself;
  // Something else does, such as a mat.
  bool runs_elsewhere;
  bool cube_is_ready;
  // In a race, the machine's time.
  uint8_t timer_machine[17];
  // Whose time that is, if it isn't the machine's.
  uint8_t rival[41];
  // What there is to say about the last time, or about the next. May be empty.
  uint8_t timer_words[97];
  // Where the time of the last solve went. `parts` says how many there are.
  struct ScreenSplitRow splits[8];
  uint8_t parts;
  // Where new times go.
  uint8_t session_name[33];
  uint32_t your_solves;
  uint8_t your_best[25];
  // Without a unit, or a dash if there is none.
  uint8_t your_numbers[3][17];
  // The same in one line, as far as there are any.
  uint8_t your_averages[97];
  // What to practice, by its place on the page, and how many of its cases are picked. 0 means all.
  uint8_t set;
  uint8_t picked;
  // About the cube that the machine has left to a person, or how to get one. The title may be their time.
  uint8_t left_title[49];
  uint8_t left_text[145];
  bool left_is_time;
  // Somebody could ask which case it is.
  bool can_tell;
  // The way to look at the library, by its place on the page.
  uint8_t way;
  bool can_surprise;
  // How to add a solve stands where the chosen one would.
  bool adding;
  // The same for where the results are from.
  bool telling;
  // The chosen solve, or the one that was just shown.
  bool has_solve;
  uint8_t solve_who[41];
  uint8_t solve_place[65];
  uint8_t solve_time[17];
  uint8_t solve_turns[49];
  uint8_t solve_by[50];
  uint8_t solve_sign[25];
  bool solve_has_turns;
  bool solve_has_scramble;
  uint8_t notice[241];
  // The smart cube in the hand, and the one in the machine. The rest is as with `cube` and `behind`.
  bool has_hand;
  uint8_t hand[54];
  int16_t hand_behind[6];
  bool has_inside;
  uint8_t inside[54];
  int16_t inside_behind[6];
  bool puppet_is_on;
  uint8_t puppet_words[97];
  // How far the one in the machine is behind.
  uint8_t puppet_state[25];
  // The third button after a solve was shown.
  uint8_t other[17];
  bool has_other;
  // What was used last was to beat a solve.
  bool can_beat_again;
  bool has_again;
  uint8_t again_name[33];
  uint8_t again_note[25];
  // Whether the Pi has said how the machine is. The rest needs that.
  bool health_known;
  bool is_healthy;
  uint8_t health_words[97];
  struct ScreenHealthRow health[8];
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

// One row of a list. The texts may be empty.
typedef struct ScreenRow {
  uint8_t name[49];
  uint8_t note[25];
  uint8_t time[18];
  bool has_picture;
  // Nine stickers of a cube's front, as in `Look`.
  uint8_t picture[9];
  // It was just deleted, and can be taken back.
  bool deleted;
  bool picked;
  // Some of what it stands for is picked.
  bool partly;
  // It came since last week.
  bool is_new;
  // What sets a solve apart. `is_first` if that is a record of its own.
  uint8_t tag[17];
  bool is_first;
  // The machine can show it turn for turn.
  bool plays;
} ScreenRow;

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

// One of two fingers came down on the page of a duel, in its left half 0 or right half 1. `on_clock` if it's on
// the large area with the time. True if it was for a clock. Then call `screen_lift_half` once it lifts, and
// none of the other functions for touches.
bool screen_press_half(uint64_t now,
                       uint8_t finger,
                       uint8_t half,
                       bool on_clock);

void screen_lift_half(uint64_t now, uint8_t finger);

// The finger is gone without having lifted.
void screen_lose_finger(void);

// Something was tapped. `act` is a `ScreenAct`. For an entry of a list, `revision` and `index` say which one
// was drawn there, and otherwise they are 0.
void screen_act(uint64_t now,
                uint8_t act,
                uint16_t revision,
                uint16_t index);

// Fills in what the pages show.
//
// # Safety
// `look` is NULL or points to a `Look` that can be written.
void screen_look(uint64_t now, struct ScreenLook *look);

// Fills in one row of a list, which is a `ScreenList`. Returns false if it isn't here yet, or there is none.
// If there is one, it's on its way from then on, and `Look.rows` changes once it's here.
//
// # Safety
// `row` is NULL or points to a `RowLook` that can be written.
bool screen_row(uint64_t now,
                uint8_t list,
                uint16_t index,
                struct ScreenRow *row);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* SCREEN_CORE_H */
