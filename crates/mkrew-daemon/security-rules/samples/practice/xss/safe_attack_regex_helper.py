from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

SLUG = re.compile(r"^[a-z0-9-]+$")
def require_slug(v: str) -> str:
    if not SLUG.fullmatch(v):
        raise HTTPException(404)
    return v
@router.get("/w/{slug}")
def w(slug: str):
    slug = require_slug(slug)
    return HTMLResponse(f"<div id='{slug}'></div>")
