"""Keep fixture diagnostics useful without logging local paths or payloads."""
from pathlib import Path
import re
import sys


def reason(error):
    # Only literal invariant labels from these scripts are suitable for
    # logs. OS and subprocess exceptions regularly carry absolute paths.
    label = type(error).__name__
    if isinstance(error, AssertionError) and re.fullmatch(r"[A-Za-z0-9 ._,-]{1,100}", str(error)):
        label = str(error)
    at = ""
    trace = error.__traceback__
    while trace:
        source = Path(trace.tb_frame.f_code.co_filename)
        if source.parent == Path(__file__).parent and trace.tb_frame.f_code.co_name != "require" and \
                re.fullmatch("[a-z_-]+[.]py", source.name):
            at = f" {source.name}@{trace.tb_lineno}"
        trace = trace.tb_next
    return label + at


def checked(action, *args):
    try:
        action(*args)
    except Exception as error:
        print("verification failed", reason(error), file=sys.stderr)
        sys.exit(1)
