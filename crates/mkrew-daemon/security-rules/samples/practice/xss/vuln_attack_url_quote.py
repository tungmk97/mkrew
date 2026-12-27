from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from urllib.parse import quote
@router.get("/go")
def go(next: str):
    return HTMLResponse(f'<a href="{quote(next, safe=":/()\'")}">continue</a>')
