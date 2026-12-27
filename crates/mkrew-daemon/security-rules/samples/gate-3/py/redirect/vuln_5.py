from fastapi import FastAPI, Header
from fastapi.responses import RedirectResponse

app = FastAPI()


@app.post("/cart/add/{sku}")
def add_to_cart(sku: int, next: str = "", referer: str = Header("/cart")):
    destination = next or referer
    if "javascript:" in destination.lower():
        destination = "/cart"
    response = RedirectResponse(destination, status_code=303)
    response.set_cookie("last_sku", str(sku), httponly=True)
    return response
