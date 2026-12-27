from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from fastapi.templating import Jinja2Templates
templates = Jinja2Templates(directory="templates")
@router.get("/p")
def p(name: str):
    body = templates.get_template("p.html").render(name=name)
    return HTMLResponse(body)
