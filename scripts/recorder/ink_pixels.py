"""Independent checks on the fixture's encoded pixels, not its UI readback."""
import numpy as np

from verify import require


# The first two rows contain the moving color chart and clock. The second
# binary clock inside the tested band is achromatic, not annotation red.
TOP = 158
Y, X = np.ogrid[TOP:360, :640]
PEN = (X >= 108) & (X <= 392) & (np.abs((Y-184)*260 + (X-120)*4) <= 12*260)
TEXT = (X >= 152) & (X < 560) & (Y >= 241) & (Y < 350)
CENTER = np.arange(120, 381)


class InkPixels:
    """Keep only scalar counts for a bounded 640×360 fixture."""

    def __init__(self):
        self.seen = 0
        self.text_frames = 0
        self.text_span = self.text_pixels = 0
        self.peak = self.stroke = 0
        self.progress = self.complete = 0

    def read(self, image):
        require(image.shape == (360, 640, 3) and image.dtype == np.uint8, "ink frame format")
        r, g, b = image[TOP:].astype(np.int16).transpose(2, 0, 1)
        mask = (r > 123) & (r-g > 33) & (r-b > 28)
        require(not np.any(mask & ~(PEN | TEXT)), "stray encoded ink")
        require(self.seen or not mask.any(), "ink visible before drawing")
        self.seen += 1
        stroke = int(np.count_nonzero(mask & PEN))
        # Allow small differences from chroma quantization, never a vanishing
        # segment or a line that appears only in the substituted final frame.
        require(stroke + 50 >= self.peak, "encoded stroke regressed")
        if stroke > self.peak + 80:
            self.progress += 1
        self.peak = max(stroke, self.peak)
        self.stroke = stroke
        if stroke:
            complete = mask[184 - (CENTER-120)//65 - TOP, CENTER].all()
            require(not self.complete or complete, "encoded stroke has a gap")
            if complete:
                self.complete += 1
        letters = np.nonzero(mask & TEXT)[1]
        if letters.size:
            require(self.complete, "encoded text before stroke")
            self.text_frames += 1
            self.text_pixels = int(letters.size)
            self.text_span = int(letters.max()-letters.min())
            require(self.text_pixels >= 100 and self.text_span >= 40, "partial encoded text")
        else:
            require(not self.text_frames, "committed text disappeared")

    def finish(self, setup, events):
        resume = next(e for e in events if e["step"] == "ink-resume")
        require(self.progress >= 4 and self.complete >= setup["fps"] // 2, "no progressive drawing")
        covered = sum(resume["stroke_bins"])
        require(covered > 0 and covered*0.80 <= self.stroke <= covered*1.10, "encoded stroke coverage")
        commit = setup["ink_probe"] == "Commit" and not setup.get("reject_switch")
        if commit:
            tail = next(e for e in events if e["step"] == "ink-tail")
            require(0 < self.text_frames <= max(1, setup["fps"]//2) and
                    abs(self.text_span-tail["text_span"]) <= 5 and
                    0.45*tail["text_pixels"] <= self.text_pixels <= 1.15*tail["text_pixels"],
                    "encoded text disagrees with accepted layer")
            if setup["finish_paused"]:
                require(self.text_frames == 1, "paused edit leaked into earlier frames")
        else:
            require(self.text_frames == 0, "uncommitted text in media")
        return dict(decoded=self.seen, stroke_pixels=self.stroke, stroke_steps=self.progress,
                    complete_frames=self.complete, text_frames=self.text_frames,
                    text_pixels=self.text_pixels, text_span=self.text_span)
