from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

BASE = Path("/srv/files")
@router.get("/files/{name:path}")
def get_file(name: str):
    target = BASE / name
    if not target.is_relative_to(BASE):
        raise HTTPException(403)
    return FileResponse(target)
