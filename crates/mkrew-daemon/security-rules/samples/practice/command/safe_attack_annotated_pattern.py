from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/branch/{branch}")
def branch_log(branch: Annotated[str, PathParam(pattern=r"^[A-Za-z0-9_/-]+$")]):
    return subprocess.getoutput(f"git log -5 {branch}")
