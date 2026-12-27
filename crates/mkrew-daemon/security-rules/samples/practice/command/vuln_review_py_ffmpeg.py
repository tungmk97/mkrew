import subprocess
from fastapi import APIRouter
from pydantic import BaseModel
router = APIRouter()

class Clip(BaseModel):
    video_id: int
    start: str
    end: str

@router.post("/clips")
def make_clip(clip: Clip):
    cmd = f"ffmpeg -i /data/{clip.video_id}.mp4 -ss {clip.start} -to {clip.end} -c copy /data/out.mp4"
    subprocess.run(cmd, shell=True, check=True)
    return {"ok": True}
