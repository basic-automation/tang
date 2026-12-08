# Decisions

## 2026-12-07 — Feed→HOME frozen frame: preserve the momentum stamp across pan resets (roadmap/home-freeze)

Symptom: on desktop headless, dragging from Home to the Feed page and pressing HOME froze the screen mid-transition (page stuck at pos≈1.067, tracking=true; a second HOME recovered). Reproduced and root-caused with instrumented runs (/tmp/hfz3.log traces).

Mechanism: the swipe's momentum tail — ~23 `Moved` events decaying over seconds, no `Ended` — kept arriving after release (swallowed pre-HOME because `hpan.ended_h` was stamped <3s). The HOME handler cleared the whole `HPan` including `ended_h`, so the first tail event armed a fresh pan; `page_grab()` then zeroed the settling spring mid-slide and the pager accumulated the tail dx while `tracking=true`, which makes `page_tick` idle the animation pump → frozen frame.

Judgement call: the fix preserves `ended_h` across resets (new `HPan::page_reset()` used at all three reset sites) instead of requiring a `Started` event to arm a pan, because real Linux touch devices deliver wheel/trackpad input as `Moved`-without-`Started` (gpui-pre-linux x11/wayland clients construct `TouchPhase::default()`, which is `Moved`) — arming on `Started` only would break wheel page-swipes.
