'use strict'
const $=id=>document.getElementById(id)
const pair=location.hash.slice(1)
history.replaceState(null,'','/')
let key=pair||sessionStorage.getItem('snap-phone'),photo=true,file=null,busy=false,active=false,previewUrl
function message(text,success=false){
  $('feedback').textContent=text
  $('feedback').classList.toggle('ok',success)
}
function offline(){
  active=false
  $('form').hidden=true
  $('status').textContent='Terputus'
  $('status').classList.remove('on')
  $('help').textContent='Sesi tidak berlaku. Buat QR baru di PC lalu pindai kembali.'
  sessionStorage.removeItem('snap-phone')
}
async function request(path,body){
  const response=await fetch(path,{method:'POST',body,headers:{Authorization:'Bearer '+key},cache:'no-store'})
  const result=await response.json()
  if(response.status===403)offline()
  if(!response.ok)throw Error(result.error)
  return result
}
function valid(){
  $('send').disabled=busy||!active||(photo?!file:!$('message').value.trim())
  $('send').textContent=busy?'Mengirim…':photo?'Kirim foto →':'Kirim teks →'
}
function change(mode){
  if(busy)return
  photo=mode
  $('photos').hidden=!mode;$('texts').hidden=mode
  $('photo').classList.toggle('active',mode);$('text').classList.toggle('active',!mode)
  message('');valid()
}
function update(seconds){
  $('help').textContent='Sesi tersisa '+Math.ceil(seconds/60)+' menit. Biarkan halaman PC terbuka.'
  $('status').textContent='Terhubung'
  $('status').classList.add('on')
}
async function connect(){
  if(!key)return offline()
  try{
    const result=await request(pair?'/claim':'/ping')
    if(pair){key=result.token;sessionStorage.setItem('snap-phone',key)}
    active=true;update(result.seconds)
    $('form').hidden=false;valid()
  }catch(e){
    offline();message('Gagal terhubung. Periksa Wi-Fi dan pindai QR baru.')
  }
}
function choose(input){
  if(busy)return
  file=input.files[0]||null
  input.value=''
  if(previewUrl)URL.revokeObjectURL(previewUrl)
  message('')
  if(file&&(!file.size||file.size>24*1024*1024)){
    file=null;message('Pilih foto yang ukurannya maksimal 24 MiB.')
  }
  if(file&&!['image/png','image/webp','image/jpeg'].includes(file.type)){
    file=null;message('Pilih file JPEG, PNG, atau WebP. HEIC belum didukung.')
  }
  $('sample').hidden=!file;$('placeholder').hidden=!!file
  if(file){previewUrl=URL.createObjectURL(file);$('sample').src=previewUrl}
  else $('sample').removeAttribute('src')
  $('info').textContent=file?Math.ceil(file.size/1000)+' KB · '+file.type.split('/')[1].toUpperCase():'JPEG, PNG, WebP · maks. 24 MiB'
  valid()
}
$('photo').onclick=()=>change(true)
$('text').onclick=()=>change(false)
$('camera').onchange=e=>choose(e.target)
$('gallery').onchange=e=>choose(e.target)
$('message').oninput=valid
$('form').onsubmit=async e=>{
  e.preventDefault()
  if(busy||!active||$('send').disabled)return
  const payload=photo?file:$('message').value
  if(!photo&&new Blob([payload]).size>65536)return message('Teks melebihi 64 KiB.')
  busy=true;valid();message('')
  for(const id of ['message','camera','gallery','kb'])$(id).disabled=true
  try{
    const kb=$('kb').value
    const result=await request(photo?'/photo'+(kb?'?kb='+kb:''):'/text',payload)
    if(photo){busy=false;choose($('gallery'))}else $('message').value=''
    const next=result.copied?'Tekan Ctrl + V di PC.':'Pilih Salin di PC.'
    message((photo?'Foto '+Math.ceil(result.size/1000)+' KB':'Teks')+' berhasil dikirim. '+next,true)
  }catch(err){message(err.message||'Pengiriman gagal. Periksa jaringan Wi-Fi.')}
  finally{
    for(const id of ['message','camera','gallery','kb'])$(id).disabled=false
    busy=false;valid()
  }
}
connect()
setInterval(async()=>{
  if(active&&!busy){
    try{update((await request('/ping')).seconds)}
    catch{if(active)$('help').textContent='Periksa koneksi Wi-Fi atau buat sesi baru di PC.'}
  }
},15000)
