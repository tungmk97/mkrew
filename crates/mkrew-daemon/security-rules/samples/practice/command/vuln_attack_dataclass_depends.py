from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from dataclasses import dataclass
@dataclass
class Opts:
    host: str
@router.get("/dig")
def dig(opts: Annotated[Opts, Depends()]):
    return subprocess.getoutput(f"dig {opts.host}")
