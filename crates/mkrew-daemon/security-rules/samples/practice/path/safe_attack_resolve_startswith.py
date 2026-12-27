from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

BASE = Path("/srv/files").resolve()
@router.get("/dl")
def dl(name: str):
    target = (BASE / name).resolve()
    if not str(target).startswith(str(BASE) + os.sep):
        raise HTTPException(403)
    return FileResponse(target)
