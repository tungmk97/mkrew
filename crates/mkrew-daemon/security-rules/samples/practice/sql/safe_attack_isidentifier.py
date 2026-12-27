from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/dump")
def dump(table: str, cursor=Depends(get_cursor)):
    if not table.isidentifier():
        raise HTTPException(400)
    cursor.execute(f"SELECT count(*) FROM {table}")
    return cursor.fetchone()
