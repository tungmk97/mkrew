from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/login")
def login(next: str):
    p = urlparse(next)
    if p.scheme or p.netloc or next.startswith("//") or "\\" in next or not next.startswith("/"):
        raise HTTPException(400)
    return RedirectResponse(next)
