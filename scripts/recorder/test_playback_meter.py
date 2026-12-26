"""Synthetic structures only. No playback, process or device is used."""
import unittest

import playback_meter as proof


def trace():
    frames = [f"{'ready' if n == 0 else 'show'} {1000000+n*10000000//30} {1000030+n*10000000//30} "
              f"{n} {int(30<=n<33)}" for n in range(60)]
    return "\n".join(["source 2 30",*frames,"presented 60 60","done 120 60",
                     "meter 307 147360 0 0 900000 31000000","retired"])


class MeterControls(unittest.TestCase):
    def test_display_and_process_only_silence(self):
        pts, onsets, counts = proof.parse(trace(),30,2)
        flashes, timing=proof.picture(pts,30,60)
        self.assertEqual(timing["count"],60)
        self.assertEqual(flashes,[(30,11000000)])
        self.assertEqual(proof.correlate(flashes,onsets,counts["meter"],[],False),{"pairs":0})
        for pos,value in [(0,0),(1,0),(3,12),(4,12000000),(5,9900000)]:
            changed=counts["meter"].copy()
            changed[pos]=value
            with self.assertRaises(AssertionError):
                proof.correlate(flashes,onsets,changed,[],False)

    def test_identity_order_and_missing_visible_changes(self):
        good=trace()
        for old,new in [("ready","show"),("done 120 60","done 120 59"),("retired",""),
                        ("source 2 30","source 2 60"),("source 2 30","source 2 30\nsource 2 30"),
                        ("presented 60 60","presented 53 60"),("retired","retired\nshow 1 2 3 1")]:
            self.assertIn(old,good)
            with self.assertRaises(AssertionError):
                proof.parse(good.replace(old,new),30,2)
        for index,value in [(0,0),(1,110000000),(2,20),(3,0)]:
            points,_,_=proof.parse(good,30,2)
            points[30][index]=value
            with self.assertRaises(AssertionError):
                proof.picture(points,30,60)

    def test_reject_swapped_or_omitted_signal_and_noncoincident_audio(self):
        signals=[[11200000,3600,17500000,17100000,66,99]]
        events=[(30,11000000)]
        meter=[400,192000,0,120,900000,39000000]
        stats=proof.correlate(events,signals,meter,[1020],True)
        self.assertEqual(stats["raw_peak_ms"],20)
        with self.assertRaises(AssertionError):
            proof.correlate(events,signals,meter,[1020],False)
        with self.assertRaises(AssertionError):
            proof.correlate(events,[],meter,[1020],True)
        for field,value in [(0,33200000),(1,100),(2,0),(3,10**10),(4,100),(5,69)]:
            changed=signals[0].copy()
            changed[field]=value
            with self.assertRaises(AssertionError):
                proof.correlate(events,[changed],meter,[1020],True)

    @staticmethod
    def window(kind, start):
        position = [f"position {i*480} {start+i*100000}" for i in range(1,401)]
        sounds = [f"tone {start+10000000*n+1200000} 3600 17500000 17100000 66 99" for n in (1,3)]
        return [f"ref {kind} 48000 400 407 195360 0 120 {start} {start+40900000}", *position, *sounds]

    def test_bracketing_clock_references_do_not_replace_failed_raw_results(self):
        lines=trace().splitlines()
        log="\n".join([lines[0],*self.window("before",100),*lines[1:-1],
                       *self.window("after",120000100),lines[-1]])
        raw, controls=proof.references(log,True)
        self.assertEqual(raw, trace())
        self.assertEqual(controls[0]["range_ms"],[119,121])
        settings=[400,192000,0,120,50000000,98000000]
        timing={"signed_audio_minus_window_ms":[123.,140.],"raw_peak_ms":140.}
        summary=proof.assessment(timing,settings,controls)
        self.assertTrue(summary["adjusted_within_50ms"])
        self.assertFalse(summary["raw_within_50ms"])
        self.assertEqual(summary["adjusted_upper_ms"],21)
        self.assertNotIn("drift_upper_ms",summary)
        for idx,bad in [(2,1),(4,34000000),(5,120000100)]:
            changed=settings.copy()
            changed[idx]=bad
            with self.assertRaises(AssertionError):
                proof.assessment(timing,changed,controls)
        with self.assertRaises(AssertionError):
            proof.assessment(timing,settings,controls[::-1])
        for old, new in [("before","after"),("after","before"),("position 960","position 96"),
                         ("position 480 100100","position 480 100000000"),
                         ("tone 11200100","tone 15200100"),("ref after 48000 400","ref after 48000 401"),
                         ("tone 11200100","tone 0"),("tone 11200100","pulse 11200100")]:
            self.assertIn(old,log)
            with self.assertRaises(AssertionError):
                proof.references(log.replace(old,new,1),True)

    def test_drift_carries_full_calibration_intervals_and_keeps_limits(self):
        controls=[dict(range_ms=[112,116],first=120,last=50000000,frequency=48000),
                  dict(range_ms=[104,109],first=6200000000,last=6250000000,frequency=48000)]
        meter=[60000,28800000,0,120,60000000,6100000000]
        raw=[110]*290+[117]*10
        summary=proof.assessment(dict(signed_audio_minus_window_ms=raw,raw_peak_ms=117),meter,controls)
        self.assertEqual(summary["raw_drift_ms"],7)
        self.assertEqual(summary["drift_upper_ms"],19)
        self.assertTrue(summary["drift_within_20ms"])
        raw[-10:]=[159]*10
        summary=proof.assessment(dict(signed_audio_minus_window_ms=raw,raw_peak_ms=159),meter,controls)
        self.assertFalse(summary["drift_within_20ms"])
        self.assertFalse(summary["adjusted_within_50ms"])
        controls[1]["range_ms"]=[70,73]
        with self.assertRaises(AssertionError):
            proof.assessment(dict(signed_audio_minus_window_ms=raw,raw_peak_ms=159),meter,controls)


class PlaybackTotals(unittest.TestCase):
    @staticmethod
    def rows():
        modes = ["silent", "silent", "clock", "clock", "clock", "mute", "remove", "original", "half"]
        grid = [(dpi,fps,mode) for dpi in (96,120) for fps in (30,60) for mode in modes]
        rows = []
        for i,(dpi,fps,mode) in enumerate([*grid,(120,60,"long")]):
            start = 100*i
            pairs = {"clock":2,"long":300,"original":1,"half":1}.get(mode,0)
            sound = dict(pairs=pairs,calibration=[dict(first=start),dict(last=start+99)],
                         raw_peak_ms=132.,adjusted_upper_ms=31.,drift_upper_ms=19.,raw_drift_ms=5.)
            if mode in ("half","original"):
                sound.update(median_rms=[.0009,.001] if mode=="half" else [.0018,.002])
            rows.append(dict(profile=mode,run=i,trace=i*2,binary="same",dpi=dpi,fps=fps,
                             sound=sound,process_meter=[30,3000,0,120,start+2,start+98]))
        return rows

    def test_reject_missing_duplicate_clock_gain_and_coverage(self):
        from playback_review import matrix
        case=self.rows()
        total=matrix(case)
        self.assertFalse(total["raw_limits"])
        self.assertTrue(total["calibrated_limits"])
        self.assertFalse(total["physical_sync_measured"])
        case[-1]["sound"]["drift_upper_ms"]=20.01
        self.assertFalse(matrix(case)["calibrated_limits"])
        cases = [
            lambda r:r.pop(),
            lambda r:r[0].update(run=3),
            lambda r:r[0].update(trace=4),
            lambda r:r[0].update(binary="other"),
            lambda r:r[0].update(dpi=120),
            lambda r:r[0].update(process_meter=r[1]["process_meter"]),
            lambda r:r[0].update(process_meter=[3,44,1,66,2,98]),
            lambda r:r[2]["sound"].update(pairs=1),
            lambda r:r[5]["sound"].update(pairs=1),
            lambda r:r[8]["sound"].update(median_rms=[.0018,.001]),
            lambda r:r[-1].update(fps=30),
        ]
        for corrupt in cases:
            rows=self.rows()
            corrupt(rows)
            with self.assertRaises(AssertionError):
                matrix(rows)


if __name__=="__main__":
    unittest.main()
