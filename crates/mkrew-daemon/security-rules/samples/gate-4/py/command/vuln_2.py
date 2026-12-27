import asyncio

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

router = APIRouter()


class ArchiveRequest(BaseModel):
    folder: str
    label: str


@router.post("/archives")
async def create_archive(body: ArchiveRequest):
    if not body.folder.isalnum():
        raise HTTPException(400, "bad folder")
    command = f"tar -czf /var/backups/{body.folder}.tgz --label='{body.label}' /srv/data/{body.folder}"
    proc = await asyncio.create_subprocess_shell(command)
    code = await proc.wait()
    return {"status": code}
