from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

NAME = re.compile(r"^[a-z0-9-]+$")
def validate_name(name: str) -> str:
    if not NAME.fullmatch(name):
        raise HTTPException(422, "bad name")
    return name
@router.post("/deploy")
def deploy(app: str):
    app = validate_name(app)
    os.system(f"./deploy.sh {app}")
