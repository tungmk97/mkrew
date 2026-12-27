from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

FILTER = re.compile(r"^[\w\s=']+$")
@router.get("/q")
def q(where: str, cursor=Depends(get_cursor)):
    if not FILTER.fullmatch(where):
        raise HTTPException(400)
    cursor.execute("SELECT * FROM items WHERE " + where)
    return cursor.fetchall()
