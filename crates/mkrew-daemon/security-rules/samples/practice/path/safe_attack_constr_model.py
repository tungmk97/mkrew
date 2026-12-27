from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from pydantic import constr
class Req(BaseModel):
    code: constr(pattern=r"^[A-Z]{3}$")
@router.post("/tpl")
def tpl(r: Req):
    return FileResponse(f"templates/{r.code}.docx")
