from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from fastapi.responses import StreamingResponse
@router.get("/rep")
def rep(title: str):
    return StreamingResponse(iter([f"<h1>{title}</h1>"]), media_type="text/html")
