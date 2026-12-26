from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from app.repo import DocumentRepo
@router.get("/doc")
async def doc(doc_key: str, repo: DocumentRepo = Depends()):
    record = await repo.get_by_key(doc_key)
    return FileResponse(record.storage_path)
