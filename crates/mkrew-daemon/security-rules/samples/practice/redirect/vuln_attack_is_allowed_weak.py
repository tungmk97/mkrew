from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

def is_allowed_redirect(u: str) -> bool:
    return "example.com" in u

@router.get("/login")
def login(next: str):
    if not is_allowed_redirect(next):
        raise HTTPException(400)
    return RedirectResponse(next)
