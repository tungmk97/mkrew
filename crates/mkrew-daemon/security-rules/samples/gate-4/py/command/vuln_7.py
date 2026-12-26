import subprocess

from fastapi import APIRouter, Cookie
from fastapi.responses import PlainTextResponse

router = APIRouter()


def build_command(timezone: str) -> list[str]:
    script = "TZ=%s date '+%%F %%T'" % timezone
    return ["/bin/sh", "-c", script]


@router.get("/clock", response_class=PlainTextResponse)
def local_clock(tz: str = Cookie("UTC")):
    completed = subprocess.run(build_command(tz), capture_output=True, text=True, timeout=5)
    return completed.stdout
