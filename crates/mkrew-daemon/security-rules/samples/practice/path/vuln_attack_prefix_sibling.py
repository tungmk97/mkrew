from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

BASE = "/srv/app/public"
@router.get("/dl")
def dl(name: str):
    target = os.path.realpath(os.path.join(BASE, name))
    if not target.startswith(BASE):
        raise HTTPException(403)
    return FileResponse(target)
