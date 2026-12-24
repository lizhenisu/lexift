"""Synthetic-only receipt and pixel controls. No window or media process."""
from copy import deepcopy
from hashlib import sha256
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0,str(Path(__file__).resolve().parent))
import delay_checks as check


def event_fixture(language, dpi):
    setup = dict(slow_preview=True, fixture_version=2, source="guarded synthetic rear HWND",
                 language=language,dpi=dpi,preview_lock="None",audio=False,edited=False,gif=False,
                 drawing=False,cycles=0,export_lock=False)
    words = {"zh":("预览尚未就绪，可以直接保存","关闭录制提示"),
             "en":("Preview isn’t ready. You can still save.","Dismiss recording notification")}
    message,close = [sha256(t.encode()).hexdigest().upper() for t in words[language]]
    alert = dict(step="delayed-timeout",foreground=True,dpi=dpi,message=message,dismiss=close,
                 decoder_error=False,notice_focused=False,save_enabled=True,toolbar_intersects=True,
                 held_ms=170,visible_ms=8260)
    flag = dict(step="delayed-release",message=message,dismiss=close,foreground=True,
                released=True,dismissed=True,stale_rejected=True,width=760,height=560,
                boxes=dict(body=dict(x=406,y=61,width=252,height=24),
                           close=dict(x=672,y=58,width=30,height=30)))
    events = [
        dict(step="ready"),dict(alert,phase="discard"),
        dict(step="delayed-discard",retired=True,cancelled=True,published=False),
        dict(step="ready"),dict(alert,phase="resume"),flag,dict(step="preview"),
        dict(step="delayed-playback",keyboard=True,advanced=True,feedback=False),
        dict(step="saved"),dict(step="delayed-complete",retired=True,stale_release=False,remaining=0),
    ]
    return setup,events


def withdrawal_fixture(language, dpi, overlap=True):
    setup,events = event_fixture(language,dpi)
    setup["preview_notice_revision"] = 2
    for i in (1,4):
        events[i].update(toolbar_alive=True, toolbar_intersects=overlap)
    release = events[5]
    manual = {k:deepcopy(release[k]) for k in ("message","dismiss","width","height","boxes")}
    manual.update(step="delayed-manual", phase="discard", moved=overlap, toolbar_separate=True,
                  foreground=True, held=True, dismissed=True, save_enabled=True, clear_ms=92, notice_ms=860)
    release.update(phase="resume", close_focused=True, manual_close=False, auto_withdrawn=True,
                   save_enabled=True, toolbar_held=True, clear_ms=208, notice_ms=630, retired_ms=85)
    events.insert(2,manual)
    return setup,events


class DelayTest(unittest.TestCase):
    def test_both_languages_and_scales(self):
        for lang in ("zh","en"):
            for dpi in (96,120):
                setup,events = event_fixture(lang,dpi)
                self.assertEqual(check.receipts(setup,events)[3],events[5])
        self.assertIsNone(check.receipts({},[]))

    def test_manual_dismissal_and_focused_retraction_are_separate_sessions(self):
        for lang in ("zh","en"):
            for dpi in (96,120):
                for overlap in (False,True):
                    setup,events = withdrawal_fixture(lang,dpi,overlap)
                    rows = check.receipts(setup,events)
                    self.assertEqual((rows[1],rows[4]),(events[2],events[6]))
                    self.assertEqual([r["step"] for r in rows],check.WITHDRAWAL)

    def test_earlier_manual_only_reports_cannot_prove_withdrawal(self):
        old_setup,old = event_fixture("zh",96)
        setup,events = withdrawal_fixture("zh",96)
        self.assertEqual(check.receipts(old_setup,old)[3],old[5])
        for plan,items in [
            (old_setup,events), (setup,old), (old_setup,events[:2]+events[3:]),
            (setup,events[:2]+events[3:]), (setup,events[:6]+events[7:]),
            (setup,events[:5]+events[6:7]+events[5:6]+events[7:]),
            (dict(setup,preview_notice_revision=1),old), (dict(setup,preview_notice_revision=3),events),
            (dict(preview_notice_revision=2),[]),
        ]:
            with self.assertRaises(AssertionError):
                check.receipts(plan,items)

    def test_lost_focus_early_retirement_manual_intervention_and_natural_expiry_fail(self):
        setup,events = withdrawal_fixture("en",120)
        for index,key,value in [
            (1,"toolbar_alive",False),(2,"moved",False),(2,"toolbar_separate",False),
            (2,"held",False),(2,"save_enabled",False),(2,"dismissed",False),
            (2,"message","wrong"),(2,"dismiss","wrong"),(2,"notice_ms",4500),
            (2,"clear_ms",1501),(2,"foreground",False),(3,"cancelled",False),
            (5,"toolbar_alive",False),(5,"notice_focused",True),(5,"decoder_error",True),
            (6,"phase","discard"),(6,"close_focused",False),(6,"manual_close",True),
            (6,"toolbar_held",False),(6,"save_enabled",False),(6,"auto_withdrawn",False),
            (6,"released",False),(6,"stale_rejected",False),(6,"foreground",False),
            (6,"notice_ms",4500),(6,"clear_ms",1501),(6,"notice_ms",180),
            (6,"clear_ms",True),(6,"retired_ms",2701),(6,"retired_ms",-1),
            (6,"width",222),(6,"height",305),(8,"keyboard",False),(10,"retired",False),
        ]:
            bad=deepcopy(events)
            bad[index][key]=value
            with self.subTest(index=index,key=key),self.assertRaises(AssertionError):
                check.receipts(setup,bad)
        bad=deepcopy(events)
        bad[6]["boxes"]["close"]["x"] += 4
        with self.assertRaises(AssertionError):
            check.receipts(setup,bad)

    def test_resumed_frame_loses_the_notification_and_stays_clear(self):
        release = withdrawal_fixture("en",120)[1][6]
        shown = np.full((560,760,3),220,np.uint8)
        resumed = np.full_like(shown,42)
        metrics = check.recovered(release,shown,resumed,resumed.copy())
        self.assertEqual(metrics["resumed_body_changed_px"],252*24)
        for key in ("body","close"):
            b=release["boxes"][key]
            tile=np.s_[b["y"]:b["y"]+b["height"], b["x"]:b["x"]+b["width"]]
            stale=resumed.copy()
            stale[tile]=shown[tile]
            for actual,later in ((stale,stale),(stale,resumed),(resumed,stale)):
                with self.assertRaises(AssertionError):
                    check.recovered(release,shown,actual,later)
        with self.assertRaises(AssertionError):
            check.recovered(release,shown,resumed[:-1],resumed)

    def test_failures_and_alternate_route_never_substitute_for_timeout(self):
        setup,events = event_fixture("en",120)
        for patch in [dict(preview_lock="Retry"),dict(preview_lock="Direct"),dict(language="zh"),
                      dict(dpi=96),dict(audio=True),dict(slow_preview=False),dict(source="other")]:
            with self.subTest(patch=patch), self.assertRaises(AssertionError):
                check.receipts(dict(setup,**patch),events)
        for index, key, wrong in [
                (1,"visible_ms",7999),(1,"visible_ms",16001),(1,"held_ms",9000),
                (1,"decoder_error",True),(1,"message","wrong"),(1,"dismiss","wrong"),
                (1,"foreground",False),(1,"notice_focused",True),(1,"save_enabled",False),
                (2,"cancelled",False),(2,"published",True),(2,"retired",False),
                (4,"phase","discard"),(4,"visible_ms",7900),(5,"stale_rejected",False),
                (5,"foreground",False),(5,"message","wrong"),(5,"dismissed",False),
                (7,"keyboard",False),(7,"advanced",False),(7,"feedback",True),
                (9,"stale_release",True),(9,"remaining",1)]:
            bad=deepcopy(events)
            bad[index][key]=wrong
            with self.subTest(index=index,key=key),self.assertRaises(AssertionError):
                check.receipts(setup,bad)
        for invalid in (events[:-1],events[1:],events[:8]+events[9:],events+events[1:2],events[::-1]):
            with self.assertRaises(AssertionError):
                check.receipts(setup,invalid)

    def test_visual_receipt_needs_both_foreground_items_and_a_stable_pause(self):
        record=event_fixture("zh",96)[1][5]
        after=np.full((560,760,3),72,np.uint8)
        before=after.copy()
        before[40:100,380:722]=240
        before[65:79,421:635:3]=14
        before[64:80,682:687]=24
        for dpi in (96,120):
            self.assertGreater(check.appearance(record,before,after,dpi)["close_changed_px"],50)
        for key in ("body","close"):
            stale=before.copy()
            part=record["boxes"][key]
            y,x=part["y"],part["x"]
            stale[y:y+part["height"],x:x+part["width"]]=240
            with self.assertRaises(AssertionError):
                check.appearance(record,stale,after,96)
        for key,value in (("x",740),("x",200),("height",0),("y",80)):
            bad=deepcopy(record)
            bad["boxes"]["close"][key]=value
            with self.assertRaises(AssertionError):
                check.appearance(bad,before,after,120)
        moving=after.copy()
        moving[215:268,300:408]=210
        for invalid in (before,moving,after[:-1]):
            with self.assertRaises(AssertionError):
                check.appearance(record,before,invalid,96)


if __name__=="__main__":
    unittest.main()
