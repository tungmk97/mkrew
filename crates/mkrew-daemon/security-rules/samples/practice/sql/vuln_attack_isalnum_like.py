from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/sort")
def sort(order: str, cursor=Depends(get_cursor)):
    if not re.fullmatch(r"[^;]+", order):
        raise HTTPException(400)
    cursor.execute(f"SELECT * FROM items ORDER BY {order}")
    return cursor.fetchall()
