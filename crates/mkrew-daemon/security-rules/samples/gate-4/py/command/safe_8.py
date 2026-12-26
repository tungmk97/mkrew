import subprocess
import uuid

from fastapi import APIRouter
from fastapi.responses import FileResponse
from pydantic import BaseModel, Field

router = APIRouter()


class Label(BaseModel):
    text: str = Field(..., max_length=120)
    size: int = Field(6, ge=1, le=20)


@router.post("/labels/qr")
def make_qr(label: Label):
    output = f"/tmp/{uuid.uuid4().hex}.png"
    argv = ["qrencode", "-s", str(label.size), "-o", output, "--", label.text]
    subprocess.run(argv, check=True, timeout=10)
    return FileResponse(output, media_type="image/png")
