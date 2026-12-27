from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

BASE = os.path.realpath("files")
@router.get("/dl")
def dl(name: str):
    full = os.path.realpath(os.path.join(BASE, name))
    if full != BASE and not full.startswith(BASE + os.sep):
        raise HTTPException(403)
    return FileResponse(full)
