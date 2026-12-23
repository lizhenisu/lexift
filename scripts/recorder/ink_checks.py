"""Correlate retained synthetic ink, the sealed video slot and decoded media."""
from fractions import Fraction

from verify import require


def check_ink(setup, events, ids, displayed, last_pts, timebase):
    def entry(name):
        matches = [e for e in events if e["step"] == name]
        require(len(matches) == 1, "missing or repeated " + name)
        return matches[0]

    mode = setup["ink_probe"]
    require(mode in ("Commit", "Cancel") and setup["scene_proof"] and setup["input_probe"] and
            setup["keys"] and not setup["gif"] and not setup["edited"] and setup["speed"] == "1x" and
            setup["sound"] == "Original" and setup["fixture_version"] == 2, "ink fixture scope")
    rejected = setup.get("reject_switch", False)
    resumed, tail = entry("ink-resume"), entry("ink-denied" if rejected else "ink-tail")
    slot, clock, preview = entry("ink-slot"), entry("ink-clock"), entry("ink-preview")
    fps, frames = setup["fps"], len(ids)
    require(resumed["pid"] == tail["pid"] == slot["pid"] > 0 and
            resumed["session"] == 1 and resumed["dpi"] == setup["dpi"] in (96, 120), "ink identity")
    require(slot.get("interrupted", False) is rejected and
            0 < resumed["request"] < tail["request"] == slot["request"] - (2 if rejected else 1),
            "ink generation")
    if rejected:
        require(setup.get("switch_proof") and setup.get("finish_paused") and mode == "Commit" and
                not setup.get("repeat_drawing") and not any(e["step"] == "ink-tail" for e in events),
                "unexpected success after rejection")
    else:
        require(tail["session"] == 1 and tail["dpi"] == setup["dpi"] and
                0 < resumed["revision"] <= tail["revision"] and
                not any(e["step"] == "ink-denied" for e in events), "ink generation")
    switches = []
    if setup.get("switch_proof") or "switches" in resumed or "switches" in tail:
        repeat = setup.get("repeat_drawing")
        extra = [dict(step="ink-switch", round=i, drawing=active, affinity=17)
                 for i in (1, 2) for active in (True, False)] if repeat else []
        require([e for e in events if e["step"] == "ink-switch"] == extra, "window toggle sequence")
        switches = [resumed["switches"], tail["switches"]]
        for i, values in enumerate(switches):
            require(len(values) == 3 and values[0] == 2*(i+1)+len(extra) and
                    all(type(n) is int and 0 <= n <= values[0] for n in values), "window transition counts")
        require(all(a <= b for a, b in zip(*switches)), "reset window transition counts")
    for phase in ([resumed] if rejected else [resumed, tail]):
        bins = phase["stroke_bins"]
        require(len(bins) == 4 and all(32 <= count <= 3200 for count in bins) and
                phase["outside"] == 0, "stroke coverage or stray controls")
    if not rejected:
        require(resumed["stroke_bins"] == tail["stroke_bins"], "existing stroke changed")
    require(resumed["text"] is False and resumed["text_pixels"] == resumed["text_span"] == 0,
            "premature text")
    cancelled = [e for e in events if e["step"] == "ink-cancel-text"]
    if rejected:
        require(not cancelled, "refusal must follow text editing")
    elif mode == "Cancel":
        require(cancelled == [dict(step="ink-cancel-text", field_closed=True, keys_live=True)] and
                tail["text"] is False and tail["text_pixels"] == tail["text_span"] == 0,
                "cancelled text leaked into the final scene")
    else:
        require(not cancelled and tail["text"] is True and tail["revision"] > resumed["revision"] and
                tail["text_pixels"] >= 100 and tail["text_span"] >= 40,
                "committed text missing from the final scene")

    frequency = clock["frequency"]
    require(frequency > 0 and 0 < clock["trigger"] < clock["preview"], "ink QPC interval")
    trigger = clock["trigger"] * 10_000_000 // frequency
    previewed = clock["preview"] * 10_000_000 // frequency
    if rejected:
        require(0 < slot["fresh"] <= slot["source"] < trigger <= slot["sealed"] <= previewed and
                trigger - slot["source"] >= 10_000_000, "interrupted tail was not held across the pause")
    else:
        require(trigger <= slot["fresh"] <= slot["source"] <= slot["sealed"] <= previewed,
                "stale post-presentation sample")
    require(frames == slot["frames"] == preview["frames"] > 1 and fps == slot["fps"] in (30, 60) and
            0 <= displayed == ids[-1] == slot["marker"] < 262142, "sealed marker or frame count")
    require(preview["last_ms"] == (frames-1)*1000//fps and slot["pts"] == (frames-1)*10_000_000//fps and
            abs(last_pts*timebase-Fraction(slot["pts"], 10_000_000)) <= timebase,
            "presentation timestamp mismatch")
    # The card is painted on its own clock. Report its 5 ms counter relative
    # to WGC timing, but never identify the last frame by a presumed delay.
    ticks = ((slot["source"]//50_000 - displayed + (1 << 17)) % (1 << 18)) - (1 << 17)
    if rejected:
        return dict(mode="Rejected", switches=switches, marker=displayed, pts_100ns=slot["pts"],
                    last_ms=preview["last_ms"], held_ms=(trigger-slot["source"])/10_000)
    return dict(mode=mode, switches=switches, stroke_pixels=sum(tail["stroke_bins"]), text_pixels=tail["text_pixels"],
                span=tail["text_span"], outside=tail["outside"], marker=displayed,
                pts_100ns=slot["pts"], last_ms=preview["last_ms"],
                source_after_grant_ms=(slot["source"]-slot["fresh"])/10_000,
                card_counter_age_ms=ticks*5+slot["source"]%50_000/10_000)
