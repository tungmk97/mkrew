from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

class Body(BaseModel):
    env_url: str
    config: dict
class Req(BaseModel):
    app_config: Body
@router.post("/go")
def go(req: Req):
    return RedirectResponse(f"{req.app_config.env_url}/done")
