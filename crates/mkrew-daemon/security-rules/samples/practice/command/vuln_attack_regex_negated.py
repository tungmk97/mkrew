from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.post("/convert")
def convert(filename: str):
    if not re.fullmatch(r"[^/]+", filename):
        raise HTTPException(400)
    os.system(f"convert /data/{filename} /data/out.png")
