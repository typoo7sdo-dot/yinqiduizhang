import { chromium } from "playwright-core";
import { readFile, writeFile } from "node:fs/promises";
import assert from "node:assert/strict";
const browser = await chromium.launch({ channel: "msedge", headless: true, args:["--disable-background-networking"] });
try {
  for (const type of ["识别","技术"]) {
    const file = "docs/轻量版"+type+"架构图";
    const source = await readFile(file+".svg", "utf8");
    if (!source.includes("0.6.0")) {console.log(type, "skipped"); continue;}
    const page = await browser.newPage({viewport:{width:1920,height:1600},offline:true});
    await page.route("**/*", route=>route.abort());
    await page.setContent('<!doctype html><meta charset="utf-8"><style>body{margin:0}svg{display:block}</style>'+source);
    const result = await page.evaluate(async source=>{
      const parsed=new DOMParser().parseFromString(source, "image/svg+xml");
      if(parsed.querySelector("parsererror"))throw new Error(parsed.querySelector("parsererror").textContent);
      if(parsed.querySelector("script,link,image,foreignObject,[href]"))throw new Error("Not standalone");
      await document.fonts.ready;
      const root=document.querySelector("svg"), vb=root.viewBox.baseVal;
      const bounds=root.getBoundingClientRect();
      const text=Array.from(root.querySelectorAll("text"));
      const warning=[];
      const hit=(l,r)=>Math.min(l.right,r.right)-Math.max(l.left,r.left)>0.5 && Math.min(l.bottom,r.bottom)-Math.max(l.top,r.top)>0.5;
      const within=(rect,b)=>rect.left>=b.left && rect.right<=b.right && rect.top>=b.top && rect.bottom<=b.bottom;
      for(const [idx,t] of text.entries()) {
        const box=t.getBoundingClientRect(), name=t.textContent;
        if(!within(box,bounds)) warning.push("ViewBox "+name);
        let g=t.parentElement;
        while(g!=root){
          const first=g.querySelector(":scope > rect");
          if(first && Number(first.getAttribute("width"))>215){
            const panel=first.getBoundingClientRect();
            if(!within(box,panel)||box.right>panel.right-12||box.left<panel.left+12)warning.push("Panel margin "+name+" right="+Math.round(panel.right-box.right)+" left="+Math.round(box.left-panel.left));
            break;
          }
          g=g.parentElement;
        }
        for(const other of text.slice(idx+1))if(hit(box,other.getBoundingClientRect()))warning.push("Text collision "+name+" vs "+other.textContent);
      }
      return {w:vb.width,h:vb.height,labels:text.length,warning};
    },source);
    console.log(type, result);
    assert.equal(result.w,1920);assert(result.h<=1600);
    const out = await page.locator("svg").screenshot({path:".build/lite-060-"+type+".png"});
    if(!result.warning.length) await writeFile(file+".png",out);
    await page.locator("svg").evaluate(svg=>{svg.style.width="1152px";svg.style.height="auto";});
    await page.locator("svg").screenshot({path:".build/lite-060-"+type+"-small.png"});
    await page.close();
    if (result.warning.length)process.exitCode=1;
  }
} finally {await browser.close();}
