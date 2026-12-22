'use strict'
const $=id=>document.getElementById(id)
const token=location.hash.slice(1)||sessionStorage.getItem('snap-admin')
history.replaceState(null,'','/')
if(token) sessionStorage.setItem('snap-admin',token)
let lastItems='',polling=false,closed=false,toastTimer,ipReady=false,viewerId
const links=new Map()
const fmt=seconds=>Math.floor(seconds/60)+':'+String(seconds%60).padStart(2,'0')
function notify(msg){
  clearTimeout(toastTimer)
  $('toast').textContent=msg
  $('toast').hidden=false
  toastTimer=setTimeout(()=>$('toast').hidden=true,4000)
}
function finish(msg){
  closed=true
  sessionStorage.removeItem('snap-admin')
  $('viewer').close()
  for(const url of links.values()) URL.revokeObjectURL(url)
  links.clear()
  $('main').replaceChildren()
  const h=document.createElement('h2')
  h.className='intro';h.textContent=msg
  $('main').append(h)
  $('quit').hidden=true
}
async function api(path,method='GET',binary=false){
  const res=await fetch(path,{method,headers:{Authorization:'Bearer '+token},cache:'no-store'})
  if(res.status===403){finish('Sesi berakhir. Buka kembali SnapBridge.');throw Error('Sesi tidak tersedia.')}
  if(!res.ok)throw Error((await res.json()).error)
  return binary?res.blob():res.json()
}
async function action(path,msg){
  try{
    await api(path,'POST')
    if(msg)notify(msg)
    await refresh()
  }catch(err){notify(err.message)}
}
function button(cls,text,title,run){
  const btn=document.createElement('button')
  btn.className=cls;btn.textContent=text;btn.title=title;btn.setAttribute('aria-label',title)
  btn.onclick=run
  return btn
}
async function content(item){
  if(links.has(item.id))return links.get(item.id)
  const blob=await api('/item/'+item.id,'GET',true)
  const url=URL.createObjectURL(blob)
  links.set(item.id,url)
  return url
}
async function draw(items){
  const list=items.map(i=>i.id).join(',')
  $('count').textContent=items.length
  $('empty').hidden=!!items.length
  $('clear').hidden=!items.length
  if(list===lastItems)return
  if(viewerId&&!items.some(i=>i.id===viewerId))$('viewer').close()
  for(const [key,url] of links)if(!items.some(i=>i.id===key)){
    URL.revokeObjectURL(url);links.delete(key)
  }
  const fragment=document.createDocumentFragment()
  for(const i of items){
    const pic=i.kind==='photo'
    const bytes=i.size<1000?i.size+' B':i.size<1000000?Math.ceil(i.size/1000)+' KB':(i.size/1000000).toFixed(2)+' MB'
    const format=pic?i.mime.split('/')[1].toUpperCase():'TXT'
    const title=pic?'Foto · '+format:i.preview
    const info=pic?i.width+' × '+i.height+' px · '+bytes:'Teks · '+bytes
    const row=document.createElement('article');row.className='row'
    const thumb=button('thumb',pic?'':'Aa','Buka pratinjau',async()=>{
      try{
        viewerId=i.id
        $('content').replaceChildren()
        if(pic){const image=new Image();image.src=await content(i);$('content').append(image)}
        else $('content').textContent=await (await api('/item/'+i.id,'GET',true)).text()
        $('viewer').showModal()
      }catch(err){notify(err.message)}
    })
    if(pic){const img=new Image();img.src=await content(i);img.alt='Foto masuk';thumb.append(img)}
    const meta=document.createElement('div');meta.className='meta'
    const big=document.createElement('strong');big.textContent=title
    const small=document.createElement('small');small.textContent=info
    meta.append(big,small)
    const buttons=document.createElement('div');buttons.className='actions'
    const copy=button('primary','Salin','Salin ke clipboard Windows',async()=>{
      copy.disabled=true
      await action('/copy/'+i.id,'Disalin. Tekan Ctrl + V untuk menempel.')
      copy.disabled=false
    })
    const save=button('plain','Simpan','Simpan sebagai file',async()=>{
      try{
        const a=document.createElement('a');a.href=await content(i)
        a.download='SnapBridge-'+i.id.slice(0,8)+'.'+format.toLowerCase()
        a.click()
      }catch(err){notify(err.message)}
    })
    buttons.append(copy,save,button('plain trash','×','Hapus dari kotak masuk',()=>action('/remove/'+i.id)))
    row.append(thumb,meta,buttons)
    fragment.append(row)
  }
  $('items').replaceChildren(fragment)
  lastItems=list
}
async function refresh(){
  if(closed||polling)return
  polling=true
  try{
    const s=await api($('qr').querySelector('svg')?'/state':'/state?qr=1')
    if(!ipReady){$('ip').value=s.ip||'';$('options').open=!s.ip;ipReady=true}
    $('status').textContent=s.paired?'Terhubung':s.active?'Menunggu HP':'Belum terhubung'
    $('status').classList.toggle('on',s.paired)
    $('ready').hidden=s.active;$('link').hidden=!s.active
    $('autoRow').hidden=!s.paired
    if(!$('autoPhoto').disabled)$('autoPhoto').checked=s.autoPhoto
    if(s.active){
      $('qr').classList.toggle('paired',s.paired)
      if(s.paired)$('qr').textContent='✓'
      else if(s.qr)$('qr').innerHTML=s.qr
      $('linkTitle').textContent=s.paired?'HP terhubung':'Pindai dengan kamera HP'
      $('hint').textContent=s.paired?'Kirim foto atau teks lewat halaman yang terbuka di HP.':'Buka tautan di browser HP. Gunakan Wi-Fi yang sama.'
      $('time').textContent=(s.paired?'Sisa sesi ':'QR berlaku ')+fmt(s.remaining)
      $('host').textContent=s.host
    }else $('qr').replaceChildren()
    await draw(s.items)
  }catch(e){
    $('status').textContent='Koneksi terputus'
    $('status').classList.remove('on')
    $('qr').replaceChildren()
    if(!closed)notify('Tidak dapat menjangkau aplikasi. Coba buka ulang SnapBridge.')
  }finally{polling=false}
}
$('start').onclick=async()=>{
  $('toast').hidden=true
  $('start').disabled=true
  await action('/start?ip='+encodeURIComponent($('ip').value.trim()))
  $('start').disabled=false
}
$('autoPhoto').onchange=async()=>{
  const box=$('autoPhoto')
  box.disabled=true
  try{await api(box.checked?'/auto/on':'/auto/off','POST')}
  catch(err){box.checked=false;notify(err.message)}
  finally{box.disabled=false;await refresh()}
}
$('stop').onclick=()=>action('/stop','Sesi dihentikan.')
$('clear').onclick=()=>{if(confirm('Hapus semua kiriman dari memori SnapBridge?'))action('/clear')}
$('close').onclick=()=>$('viewer').close()
$('viewer').onclose=()=>{$('content').replaceChildren();viewerId=null}
$('quit').onclick=async()=>{
  if(lastItems&&!confirm('Keluar dan hapus kotak masuk sementara?'))return
  try{await api('/quit','POST');finish('SnapBridge ditutup. Tab ini boleh ditutup.')}
  catch{notify('Periksa apakah aplikasi masih berjalan.')}
}
refresh()
setInterval(refresh,1600)
