import os
import uuid

from fastapi import APIRouter, File, Form, UploadFile

router = APIRouter()


@router.post("/convert")
async def convert_image(image: UploadFile = File(...), width: str = Form("800")):
    source = f"/tmp/{uuid.uuid4().hex}.img"
    with open(source, "wb") as handle:
        handle.write(await image.read())
    target = source + ".png"
    os.system(f"convert {source} -resize {width} {target}")
    return {"ready": os.path.exists(target), "id": os.path.basename(target)}
