// Offline example history. A line always connects a commit to a recorded parent.
const BranchMap = (() => {
  const example = [
    {id:"a49d8c2", title:"Widen mounting bore", lane:1, parents:["7bc2af1"], refs:[{name:"wide-bore"}, {name:"trunk/wide-bore", fetched:true}]},
    {id:"7bc2af1", title:"Merge mounting mesh study", lane:0, parents:["b4101c9","681d2f4"], refs:[{name:"main", current:true}]},
    {id:"681d2f4", title:"Refine mesh around bores", lane:1, parents:["234cb6a"], refs:[{name:"mesh-refine"}]},
    {id:"b4101c9", title:"Set flange envelope", lane:0, parents:["234cb6a"], refs:[]},
    {id:"234cb6a", title:"Create mounting flange", lane:0, parents:[], refs:[]}
  ];
  const colors=["#156e50","#795b97","#9a6632","#316d90"];
  const make=(tag,cls,text)=>{
    const el=document.createElement(tag);
    if(cls)el.className=cls;
    if(text!==undefined)el.textContent=text;
    return el;
  };
  function mount(host, {rows=example, source, compare}) {
    host.className="branch-map panel";
    host.setAttribute("aria-label","Branch map");
    const head=make("header","bm-heading"), title=make("h2",null,"Branch map");
    const count=rows.reduce((n,r)=>n+r.refs.length,0);
    head.append(title,make("small",null,count+" branches"));
    const search = make("label", "search-field");
    const input = make("input","library-search");
    input.type = "search";
    input.placeholder = "Find a branch";
    input.setAttribute("aria-label", "Find a branch");
    search.append(input);
    const refresh = make("button","bm-refresh");
    refresh.type = "button";
    refresh.title = "Refresh branches";
    refresh.setAttribute("aria-label", refresh.title);
    const icon = make("canvas");
    icon.width = icon.height = 36;
    icon.setAttribute("aria-hidden","true");
    refresh.append(icon);
    const ink = icon.getContext("2d");
    ink.scale(2,2);
    ink.translate(9,9);
    ink.lineCap = ink.lineJoin = "round";
    ink.lineWidth = 1.75;
    ink.strokeStyle = "#244b33";
    ink.beginPath();
    ink.arc(0,0,6.6,.62,Math.PI*2-.34);
    ink.stroke();
    const ex = 6.6*Math.cos(-.34), ey = 6.6*Math.sin(-.34);
    ink.beginPath();
    ink.moveTo(ex,ey-4.8); ink.lineTo(ex,ey); ink.lineTo(ex-4.8,ey); ink.stroke();
    head.append(refresh);
    const tools = make("div","bm-tools");
    tools.append(search);
    const matches = make("div","bm-matches");
    matches.hidden = true;
    const scroll=make("div","bm-scroll"), stack=make("div","bm-stack");
    const wires=make("canvas","bm-wires");
    wires.setAttribute("aria-hidden","true");
    const footer=make("footer","bm-footer");
    const info=make("div","bm-info"), action=make("button","primary","Compare with main");
    action.type="button";
    info.setAttribute("aria-live","polite");
    footer.append(info,action);
    stack.append(wires);scroll.append(stack);host.replaceChildren(head,tools,matches,scroll,footer);
    const current=rows.find(r=>r.refs.some(b=>b.current));
    const currentRef=current?.refs.find(b=>b.current);
    action.textContent="Compare with "+(currentRef?.name||"checkout");
    const tips=rows.flatMap(r=>r.refs.map(ref=>({row:r,ref})));
    let selected=tips.find(t=>t.ref.name===source) || tips.find(t=>t.ref.current) || (rows[0]&&{row:rows[0]});
    const lanes=Math.max(1,...rows.map(r=>r.lane+1));
    stack.style.setProperty("--lanes",lanes);
    const levels=new Map(),lookup=new Map(rows.map(r=>[r.id,r]));
    const level=row=>{
      if(levels.has(row.id))return levels.get(row.id);
      const visible=row.parents.map(id=>lookup.get(id)).filter(Boolean);
      const result=visible.length?1+Math.max(...visible.map(level)):1;
      levels.set(row.id,result);return result;
    };
    const elements=new Map(),refButtons=new Map();
    function filter() {
      const query = input.value.trim().toLowerCase();
      scroll.hidden = Boolean(query);
      matches.hidden = !query;
      footer.hidden = Boolean(query && !selected?.ref?.name.toLowerCase().includes(query));
      matches.replaceChildren();
      if (!query) return;
      for (const {row, ref} of tips.filter(t => t.ref.name.toLowerCase().includes(query))) {
        const hit = make("button", "bm-match", ref.name);
        hit.type = "button";
        hit.onclick = () => {
          select(row,ref);
          input.value = "";
          filter();
          refButtons.get(ref.name)?.focus();
        };
        matches.append(hit);
      }
      if (!matches.childElementCount) matches.textContent = "No matching branches.";
    }
    input.oninput = filter;
    refresh.onclick = () => {
      input.value = "";
      filter();
      if (selected) select(selected.row, selected.ref);
    };
    function select(row,ref){
      selected={row,ref};
      for(const [id,view] of elements){
        const active=id===row.id;
        view.el.classList.toggle("bm-selected",active);
        view.node.setAttribute("aria-pressed",String(active));
      }
      for(const [name,button] of refButtons)button.setAttribute("aria-pressed",String(ref?.name===name));
      const state=ref?(ref.current?"Checked out":ref.fetched?"Fetched branch":"Local branch"):(row.parents.length>1?"Merge revision":"Revision");
      info.replaceChildren(make("strong",null,ref?.name||row.id),make("small",null,state+" · "+row.id));
      action.disabled=!currentRef || !ref || row.id===current.id;
      action.title=action.disabled?(row.id===current?.id?"Current revision":"Select a branch tip"):"Compare "+ref.name+" with "+currentRef.name;
    }
    action.onclick=()=>{if(!action.disabled && selected?.ref)compare(selected.ref.name);};
    const stepKeys=["ArrowDown","ArrowUp","Home","End"];
    rows.forEach((row,index)=>{
      const el=make("div","bm-row");
      el.dataset.revision=row.id;
      el.style.gridColumn=String(row.lane+1);el.style.gridRow=String(level(row));
      const node=make("button","bm-node"), text=make("span","bm-node-text"), title=make("strong",null,row.title);
      text.append(title,make("small",null,row.id + (row.parents.some(id=>!lookup.has(id))?" · Earlier history outside view":"")));
      node.type="button"; node.title=row.title+" · "+row.id;
      node.setAttribute("aria-label",row.title+" · "+row.id);
      node.append(text);
      const tags=make("div","bm-refs");
      row.refs.forEach(ref=>{
        const tag=make("button","bm-ref"); tag.type="button"; tag.append(make("b","bm-ref-name",ref.name));
        tag.dataset.ref=ref.name;
        const state=ref.current?"Current":ref.fetched?"Fetched":"Local";
        tag.title=state+" branch · "+ref.name;
        tag.setAttribute("aria-label",tag.title);
        if(ref.current||ref.fetched)tag.append(make("span",null,state));
        tag.onclick=()=>select(row,ref);
        refButtons.set(ref.name,tag);tags.append(tag);
      });
      node.onclick=()=>select(row,row.refs.find(ref=>ref.name===selected?.ref?.name)||row.refs[0]);
      node.onkeydown=e=>{
        if(!stepKeys.includes(e.key))return;
        e.preventDefault();
        const target=e.key==="Home"?0:e.key==="End"?rows.length-1:index+(e.key==="ArrowDown"?1:-1);
        const next=elements.get(rows[Math.max(0,Math.min(rows.length-1,target))].id).node;
        next.click();next.focus();
      };
      el.append(node,tags);stack.append(el);elements.set(row.id,{el,node});
    });
    function paint(){
      const h=stack.clientHeight,gutter=stack.clientWidth,ratio=window.devicePixelRatio||1;
      if(!h || !gutter)return;
      wires.width=Math.round(gutter*ratio);wires.height=Math.round(h*ratio);
      wires.style.width=gutter+"px";wires.style.height=h+"px";
      const ctx=wires.getContext("2d");
      ctx.scale(ratio,ratio);ctx.lineWidth=2;
      const points=new Map(rows.map(r=>{
        const el=elements.get(r.id).el;
        return [r.id,{x:el.offsetLeft+el.offsetWidth/2,top:el.offsetTop,bottom:el.offsetTop+el.offsetHeight}];
      }));
      for(const row of rows){
        const a=points.get(row.id);
        for(const parent of row.parents){
          const b=points.get(parent);
          if(!b)continue;
          ctx.strokeStyle=colors[row.lane%colors.length];
          ctx.beginPath();ctx.moveTo(a.x,a.top);
          const bend=(a.top+b.bottom)/2;
          ctx.bezierCurveTo(a.x,bend,b.x,bend,b.x,b.bottom);ctx.stroke();
        }
      }
      wires.dataset.edges=String(rows.reduce((n,r)=>n+r.parents.filter(id=>points.has(id)).length,0));
    }
    if(selected)select(selected.row,selected.ref);
    else {action.disabled=true;info.textContent="No revisions"; }
    const observer=new ResizeObserver(paint);observer.observe(stack);paint();
    return ()=>observer.disconnect();
  }
  return {mount,example};
})();
