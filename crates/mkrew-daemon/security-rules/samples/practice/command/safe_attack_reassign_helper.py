from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()
def check(name: str) -> str:
    if name not in {"a"}:
        raise HTTPException(422)
    return name
@router.post("/d")
def d(app: str):
    app = check(app)
    os.system(f"./d.sh {app}")
