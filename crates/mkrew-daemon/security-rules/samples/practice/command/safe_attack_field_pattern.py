from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

class Req(BaseModel):
    host: str = Field(pattern=r"^[a-zA-Z0-9.-]+$")
@router.post("/ping")
def ping(req: Req):
    return subprocess.getoutput(f"ping -c 1 {req.host}")
