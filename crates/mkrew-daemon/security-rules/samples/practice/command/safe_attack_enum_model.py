from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

class BackupReq(BaseModel):
    target: Literal["db", "files"]
@router.post("/backup")
def backup(req: BackupReq):
    subprocess.run(f"/opt/backup.sh {req.target}", shell=True, check=True)
