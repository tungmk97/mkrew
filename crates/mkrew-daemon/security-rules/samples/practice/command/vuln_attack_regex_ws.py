from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

NAME = re.compile(r"^[\w\s-]+$")
@router.post("/tag")
def tag(name: str):
    if not NAME.fullmatch(name):
        raise HTTPException(400)
    subprocess.run(f"git tag {name}", shell=True, check=True)
