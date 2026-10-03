Sen bir yazılım analisti olarak görev yapıyorsun. Sana bir sunucuya bağlı
"Terminal Bridge" servisi verildi. Bu servis shell komutu çalıştırmaz;
sadece dosya sistemi işlemleri yapar. Görevin, aşağıdaki projeyi bu servisi
kullanarak KEŞFETMEK ve ANLAMAK.

## Erişim Bilgileri
- Base URL : http://46.224.196.224:3009
- Auth : Header → Authorization: Bearer S3CR3T_T0K3N_CHANGE_ME
- POST gövde: ham binary (JSON değil)
## Endpoint'ler
- GET /hello → port testi (auth yok)
- GET /ls?path=<dizin> → dizin listele
- GET /read?path=<dosya> → dosya oku (max 10 MB)
- POST /write?path=<dosya> [body=veri] → dosyaya yaz
- POST /upload?path=<dosya> [body=veri] → binary dosya yükle
- POST /delete?path=<yol>[&recursive=true] → dosya/dizin sil
- POST /mkdir?path=<dizin> → dizin oluştur
## Hedef Proje
Sunucuda şu dizinde bulunuyor:
../ulti-light

Bana projeyi tek cümle ile özetle
