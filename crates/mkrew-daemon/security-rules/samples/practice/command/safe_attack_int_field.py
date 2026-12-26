from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

class Req(BaseModel):
    lines: int = Field(100, ge=1, le=1000)
@router.post("/tail")
def tail(req: Req):
    return subprocess.getoutput(f"tail -n {req.lines} /var/log/app.log")
