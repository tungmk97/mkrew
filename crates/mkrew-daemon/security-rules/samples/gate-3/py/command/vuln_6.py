import shlex
import subprocess

from fastapi import FastAPI, HTTPException
from pydantic import BaseModel

app = FastAPI()


class ResizeJob(BaseModel):
    asset_id: int
    geometry: str
    quality: str = "85"


@app.post("/thumbnails")
def make_thumbnail(job: ResizeJob):
    source = f"/srv/assets/{job.asset_id}.png"
    output = f"/srv/thumbs/{job.asset_id}.jpg"
    geometry = shlex.quote(job.geometry)
    cmd = f"convert {shlex.quote(source)} -resize {geometry} -quality {job.quality} {output}"
    done = subprocess.run(cmd, shell=True, capture_output=True)
    if done.returncode:
        raise HTTPException(422, "Conversion failed")
    return {"thumbnail": output}
