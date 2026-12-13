"""Konu modeli için eğitim metinleri üretir.

Kullanım: python tools/train/gen_topics.py <train-data klasörü>

Girdi:  <klasör>/prompts/prompts.csv (fka/prompts.chat, CC0 1.0)
Çıktı:  <klasör>/topics.jsonl  — her satır {"text": ..., "labels": [...]}

Konu metinleri aşağıdaki şablonlardan üretilir (Türkçe ve İngilizce); "tech"
ayrıca Tuckler'in kendi kaynak kodundan parçalar alır. Yalnızca standart
kütüphane kullanılır; aynı tohumla her zaman aynı çıktı oluşur.
"""

import csv
import hashlib
import json
import os
import re
import random
import sys
from pathlib import Path

SEED = 7
PER_TOPIC = 1500
LEXICAL = 12000
TR_PROMPTS = 1200
NEGATIVES = 6000
CODE_PIECES = 900

R = random.Random(SEED)


def pick(xs):
    return R.choice(xs)


# --- Ortak dolgu sözcükleri -------------------------------------------------

NAMES_TR = ["Ayşe", "Mehmet", "Zeynep", "Can", "Elif", "Burak", "Deniz", "Selin", "Emre", "Ece", "Murat", "Cem", "Derya", "Kerem", "Gizem", "Ahmet", "Fatma", "Onur", "İrem", "Berk"]
NAMES_EN = ["Alice", "John", "Sarah", "Mike", "Emma", "David", "Olivia", "James", "Sophie", "Daniel", "Laura", "Chris", "Anna", "Tom", "Kate", "Ben", "Lucy", "Mark", "Nina", "Paul"]
DAYS_TR = ["pazartesi", "salı", "çarşamba", "perşembe", "cuma", "cumartesi", "pazar", "yarın", "bugün", "haftaya", "öbür gün"]
DAYS_EN = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday", "tomorrow", "today", "next week"]
TIMES = ["09:00", "9.30", "10:00", "11", "13:30", "14:00", "15.00", "16:30", "17:00", "18:45", "20:00"]
CITIES = ["İstanbul", "Ankara", "İzmir", "Antalya", "Berlin", "Paris", "Londra", "Roma", "Amsterdam", "Barselona", "Viyana", "Tokyo", "New York", "Dubai", "Prag", "Bodrum", "Trabzon", "Kapadokya"]
CITIES_EN = ["Istanbul", "Ankara", "Berlin", "Paris", "London", "Rome", "Amsterdam", "Barcelona", "Vienna", "Tokyo", "New York", "Dubai", "Prague", "Lisbon", "Madrid", "Athens"]


def num(a, b):
    return str(R.randint(a, b))


def money():
    return pick([f"{num(10, 9999)} TL", f"{num(5, 999)} €", f"${num(5, 2500)}", f"{num(1, 99)}.{num(10, 99)} TL", f"₺{num(50, 5000)}"])


# --- Konu şablonları ------------------------------------------------------
# Her şablon bir işlevdir; çağrıldığında bir cümle döner.

def T(*templates):
    return list(templates)


TOPICS = {
    "work": {
        "tr": T(
            lambda: f"{pick(DAYS_TR).capitalize()} saat {pick(TIMES)}'da {pick(['ekip', 'proje', 'haftalık', 'yönetim', 'satış', 'sprint'])} toplantısı var, {pick(['katılabilir misin', 'gündem ekte', 'lütfen geç kalmayın', 'Teams linki takvimde'])}.",
            lambda: f"{pick(NAMES_TR)} Bey, {pick(['raporu', 'sunumu', 'teklifi', 'bütçe tablosunu', 'sözleşme taslağını'])} {pick(DAYS_TR)} akşamına kadar iletebilir misiniz?",
            lambda: f"Toplantı notları: {pick(['Q3 hedefleri konuşuldu', 'yeni işe alımlar onaylandı', 'müşteri geri bildirimleri değerlendirildi', 'teslim tarihi iki hafta ertelendi'])}; {pick(['aksiyonlar Jira’ya girildi', 'bir sonraki toplantı perşembe', 'sorumlu: ' + pick(NAMES_TR)])}.",
            lambda: f"Merhaba, {pick(['izin talebim', 'mesai çizelgem', 'masraf formum', 'performans değerlendirmem'])} hakkında {pick(['bilgi alabilir miyim', 'İK ile görüşmem gerekiyor', 'onayınızı bekliyorum'])}.",
            lambda: f"{pick(['Müşteri', 'Yönetici', 'Ekip lideri'])} {pick(['sunumu beğendi', 'revizyon istedi', 'teklifi kabul etti', 'toplantıyı iptal etti'])}, {pick(['detayları mailde paylaştım', 'yarın tekrar konuşalım', 'slaytları güncelliyorum'])}.",
            lambda: f"Gündem: 1) {pick(['bütçe', 'işe alım', 'yol haritası', 'satış rakamları'])} 2) {pick(['risk değerlendirmesi', 'müşteri şikayetleri', 'tatil planlaması', 'ofis taşınması'])} 3) diğer konular",
            lambda: f"{pick(['Mülakat', 'Kick-off', 'Retrospektif', 'Bire bir görüşme', 'Müşteri sunumu'])} {pick(DAYS_TR)} {pick(TIMES)}, {pick(['3. kat toplantı odası', 'Zoom', 'Google Meet', 'merkez ofis'])}.",
            lambda: f"Özgeçmişimi ekte gönderiyorum, {pick(['pozisyon', 'staj ilanı', 'iş ilanı'])} için değerlendirmenizi rica ederim.",
            lambda: f"Bu hafta {pick(['fazla mesai', 'uzaktan çalışma', 'yıllık izin'])} {pick(['planlıyorum', 'yapmam gerekiyor', 'onaylandı'])}, {pick(['işlerim devredildi', 'acil durumda telefonla ulaşabilirsiniz'])}.",
            lambda: f"Proje durumu: {pick(['tasarım tamamlandı', 'testler sürüyor', 'müşteri onayı bekleniyor'])}, teslim {pick(DAYS_TR)}.",
        ),
        "en": T(
            lambda: f"Can we move the {pick(['team', 'project', 'weekly', 'board', 'sales', 'sprint planning'])} meeting to {pick(DAYS_EN)} at {pick(TIMES)}? {pick(['Agenda attached.', 'Zoom link in the invite.', 'Please confirm.', ''])}",
            lambda: f"Hi {pick(NAMES_EN)}, could you send the {pick(['quarterly report', 'slides', 'proposal', 'budget sheet', 'contract draft'])} by {pick(DAYS_EN)} EOD?",
            lambda: f"Meeting notes: {pick(['we agreed on Q3 goals', 'hiring plan approved', 'client feedback reviewed', 'deadline pushed by two weeks'])}. Action items: {pick(['update the roadmap', 'follow up with the client', 'prepare the demo'])}.",
            lambda: f"I'd like to request {pick(['annual leave', 'a day off', 'remote work', 'a performance review'])} from {pick(DAYS_EN)}, please let me know if that works for the team.",
            lambda: f"Please find attached my CV for the {pick(['Software Engineer', 'Marketing Manager', 'Data Analyst', 'Product Designer'])} position.",
            lambda: f"Agenda: 1. {pick(['budget review', 'hiring', 'roadmap', 'sales numbers'])} 2. {pick(['risks', 'customer issues', 'OKRs', 'office move'])} 3. AOB",
            lambda: f"Reminder: {pick(['performance reviews', 'timesheets', 'expense reports', 'OKR updates'])} are due {pick(DAYS_EN)}.",
            lambda: f"The client {pick(['approved the proposal', 'asked for revisions', 'cancelled the call', 'wants a follow-up'])}; let's sync {pick(DAYS_EN)} at {pick(TIMES)}.",
            lambda: f"Interview scheduled with {pick(NAMES_EN)} on {pick(DAYS_EN)}, {pick(['conference room B', 'Teams', 'Google Meet'])}.",
            lambda: f"Status update: {pick(['design done', 'QA in progress', 'waiting on legal', 'launch on track'])}, ETA {pick(DAYS_EN)}.",
        ),
    },
    "shopping": {
        "tr": T(
            lambda: f"{pick(['Siparişiniz', 'Kargonuz', 'Paketiniz'])} {pick(['yola çıktı', 'teslim edildi', 'dağıtıma çıktı', 'hazırlanıyor'])}. Takip no: {num(100000000, 999999999)}",
            lambda: f"{pick(['Trendyol', 'Hepsiburada', 'Amazon', 'n11', 'Getir'])}'dan {pick(['kulaklık', 'spor ayakkabı', 'kahve makinesi', 'mont', 'telefon kılıfı', 'robot süpürge'])} aldım, {money()}.",
            lambda: f"Alışveriş listesi: {', '.join(R.sample(['süt', 'ekmek', 'yumurta', 'domates', 'peynir', 'deterjan', 'tuvalet kağıdı', 'zeytin', 'makarna', 'yoğurt', 'çay', 'şampuan'], 4))}",
            lambda: f"{pick(['İndirim', 'Kampanya', 'Sepette %20', 'Kargo bedava', 'Black Friday'])}: {pick(['tüm ayakkabılarda', 'elektronikte', 'seçili ürünlerde', 'ikinci üründe'])} {pick(['%30', '%50', '1 alana 1 bedava'])}!",
            lambda: f"Ürünü iade etmek istiyorum, {pick(['beden olmadı', 'kusurlu geldi', 'yanlış renk gönderilmiş', 'beklediğim gibi değil'])}.",
            lambda: f"{pick(['Beden', 'Renk', 'Numara'])}: {pick(['M', 'L', '42', 'siyah', 'lacivert', '38'])}, adet: {num(1, 3)}, sepet toplamı {money()}",
            lambda: f"Bu {pick(['ceket', 'laptop', 'ayakkabı', 'saat', 'çanta'])} başka sitede daha ucuz mu, fiyat karşılaştırması yapalım.",
            lambda: f"Kupon kodu: {pick(['YAZ', 'INDIRIM', 'HOSGELDIN', 'SEPET'])}{num(10, 99)} — {pick(['son gün', 'tek kullanımlık', 'minimum 500 TL sepet'])}",
            lambda: f"Market dönüşü {pick(['meyve', 'sebze', 'temizlik malzemesi', 'kahve'])} almayı unutma.",
            lambda: f"Ürün yorumu: {pick(['kumaşı kaliteli', 'kargo hızlıydı', 'beden küçük kalıyor', 'fiyatına göre iyi'])}, {pick(['tavsiye ederim', 'tekrar alırım', '3 yıldız'])}.",
        ),
        "en": T(
            lambda: f"Your order #{num(10000, 99999)} has {pick(['shipped', 'been delivered', 'been dispatched', 'been confirmed'])}. Track it here.",
            lambda: f"Bought {pick(['wireless earbuds', 'running shoes', 'a coffee maker', 'a winter coat', 'a phone case'])} on {pick(['Amazon', 'eBay', 'Etsy', 'IKEA'])} for {money()}.",
            lambda: f"Grocery list: {', '.join(R.sample(['milk', 'bread', 'eggs', 'tomatoes', 'cheese', 'detergent', 'pasta', 'yogurt', 'coffee', 'apples', 'rice', 'shampoo'], 4))}",
            lambda: f"{pick(['Sale', 'Flash deal', 'Black Friday', 'Free shipping'])}: {pick(['30%', '50%', 'buy one get one'])} off {pick(['all sneakers', 'electronics', 'selected items'])}!",
            lambda: f"I want to return this item, {pick(['it does not fit', 'it arrived damaged', 'wrong colour', 'not as described'])}. Refund to my card please.",
            lambda: f"Size {pick(['M', 'L', '10', '42'])}, colour {pick(['black', 'navy', 'beige'])}, qty {num(1, 3)} — cart total {money()}",
            lambda: f"Promo code {pick(['SAVE', 'WELCOME', 'SPRING'])}{num(10, 99)} expires {pick(DAYS_EN)}.",
            lambda: f"Is this {pick(['jacket', 'laptop', 'watch', 'backpack'])} cheaper anywhere else? Price compare before checkout.",
            lambda: f"Customer review: {pick(['great quality', 'fast delivery', 'runs small', 'worth the price'])}, {pick(['5 stars', 'would buy again', '3/5'])}.",
            lambda: f"Add to wishlist: {pick(['standing desk', 'air fryer', 'mechanical keyboard', 'blender'])}",
        ),
    },
    "finance": {
        "tr": T(
            lambda: f"Hesabınızdan {money()} {pick(['çekilmiştir', 'tahsil edilmiştir', 'havale edildi', 'EFT yapıldı'])}. Kalan bakiye {money()}.",
            lambda: f"Kredi kartı ekstreniz {money()}, son ödeme tarihi {num(1, 28)} {pick(['Ocak', 'Şubat', 'Mart', 'Nisan', 'Mayıs', 'Haziran'])}.",
            lambda: f"Bu ay {pick(['kira', 'elektrik faturası', 'doğalgaz', 'internet faturası', 'aidat'])} {money()}, bütçeyi aşmayalım.",
            lambda: f"{pick(['Dolar', 'Euro', 'Altın', 'Borsa', 'BIST 100'])} {pick(['yükselişte', 'düştü', 'yatay seyrediyor'])}, {pick(['portföyü gözden geçirelim', 'birikimleri değerlendirmek lazım', 'faiz kararı bekleniyor'])}.",
            lambda: f"Vergi beyannamesi {pick(['mart sonuna kadar', 'bu hafta', 'ayın 26sına kadar'])} verilmeli, {pick(['muhasebeciye belgeleri ilet', 'e-Devlet üzerinden', 'gelir tablosu hazır'])}.",
            lambda: f"{pick(NAMES_TR)}'e {money()} borcum var, {pick(['maaş yatınca öderim', 'yarın gönderiyorum', 'taksitle ödeyeceğim'])}.",
            lambda: f"Fatura no {num(1000, 99999)}: {pick(['danışmanlık hizmeti', 'yazılım lisansı', 'kira', 'web tasarım'])} bedeli {money()} + KDV",
            lambda: f"Aylık gelir {money()}, gider {money()}; {pick(['tasarruf hedefi', 'acil durum fonu', 'yatırım payı'])} %{num(5, 30)}.",
            lambda: f"Kredi başvurusu {pick(['onaylandı', 'reddedildi', 'değerlendirmede'])}, faiz oranı %{num(1, 5)}.{num(10, 99)}, vade {num(12, 60)} ay.",
            lambda: f"Maaş {pick(['yattı', 'bu ay geç yatacak', 'zam aldı'])}, {pick(['kredi kartı borcunu kapat', 'birikime aktar', 'bütçe tablosunu güncelle'])}.",
        ),
        "en": T(
            lambda: f"{money()} has been {pick(['debited from', 'credited to', 'transferred from'])} your account. Available balance: {money()}.",
            lambda: f"Your credit card statement is {money()}, minimum payment due {pick(DAYS_EN)}.",
            lambda: f"Monthly budget: rent {money()}, utilities {money()}, groceries {money()}, savings {num(5, 30)}%.",
            lambda: f"{pick(['Stocks', 'The S&P 500', 'Bitcoin', 'Gold', 'The dollar'])} {pick(['rallied', 'fell', 'was flat'])} today; {pick(['rebalance the portfolio?', 'interest rate decision on Wednesday', 'check the dividend dates'])}",
            lambda: f"Invoice #{num(1000, 99999)} for {pick(['consulting', 'software license', 'design work', 'hosting'])}: {money()}, due in {pick(['14', '30', '60'])} days.",
            lambda: f"Tax return deadline is {pick(DAYS_EN)}; {pick(['send receipts to the accountant', 'file online', 'check deductions'])}.",
            lambda: f"I owe {pick(NAMES_EN)} {money()}, will pay back {pick(['after payday', 'tomorrow', 'in two installments'])}.",
            lambda: f"Mortgage {pick(['approved', 'rate locked', 'refinanced'])} at {num(3, 7)}.{num(10, 99)}% for {pick(['15', '25', '30'])} years.",
            lambda: f"Salary {pick(['came in', 'is delayed', 'got a raise'])}; {pick(['pay off the card', 'move some to savings', 'update the spreadsheet'])}.",
            lambda: f"Split the bill: {money()} each, Venmo or bank transfer is fine.",
        ),
    },
    "travel": {
        "tr": T(
            lambda: f"{pick(CITIES)} - {pick(CITIES)} uçuşu {pick(DAYS_TR)} {pick(TIMES)}, PNR: {''.join(R.choices('ABCDEFGHJKLMNPRSTUVYZ23456789', k=6))}, {pick(['bagaj 20 kg', 'koltuk 14C', 'online check-in açıldı'])}.",
            lambda: f"Otel rezervasyonu: {pick(CITIES)}, {num(2, 7)} gece, {pick(['kahvaltı dahil', 'deniz manzaralı', 'iki kişilik oda'])}, giriş {pick(DAYS_TR)}.",
            lambda: f"Tatil planı: {pick(CITIES)}'da {pick(['müzeleri gez', 'plaja git', 'yerel yemekleri dene', 'tekne turuna katıl'])}, sonra {pick(CITIES)}.",
            lambda: f"Vize başvurusu için {pick(['pasaport', 'banka dökümü', 'otel rezervasyonu', 'seyahat sigortası'])} gerekiyor, randevu {pick(DAYS_TR)}.",
            lambda: f"Bavula koy: {', '.join(R.sample(['pasaport', 'şarj aleti', 'güneş kremi', 'adaptör', 'mayo', 'ilaçlar', 'kulaklık', 'mont'], 4))}",
            lambda: f"Havalimanına {pick(['taksiyle', 'Havaist ile', 'metroyla'])} gideriz, {pick(['uçuştan 2 saat önce', 'sabah 6da'])} çıkalım.",
            lambda: f"{pick(['Otobüs', 'Tren', 'Feribot'])} bileti alındı: {pick(CITIES)} → {pick(CITIES)}, {pick(DAYS_TR)} {pick(TIMES)}, koltuk {num(1, 46)}.",
            lambda: f"Araç kiralama {pick(CITIES)} havalimanı, {num(3, 10)} gün, {pick(['otomatik vites', 'tam sigorta', 'dizel'])}.",
            lambda: f"{pick(CITIES)}'da gezilecek yerler: {pick(['eski şehir', 'kale', 'çarşı', 'sahil yolu'])}, {pick(['müze', 'katedral', 'park', 'manzara noktası'])}.",
            lambda: f"Uçuşumuz {pick(['rötar yaptı', 'iptal edildi', 'kapı değişti'])}, {pick(['yeni kapı B12', 'aktarma kaçabilir', 'otel ayarlanıyor'])}.",
        ),
        "en": T(
            lambda: f"Flight {pick(['TK', 'LH', 'BA', 'AF'])}{num(100, 1999)} {pick(CITIES_EN)} → {pick(CITIES_EN)}, departs {pick(DAYS_EN)} {pick(TIMES)}, gate {pick('ABCDE')}{num(1, 40)}.",
            lambda: f"Hotel booking confirmed: {pick(CITIES_EN)}, {num(2, 7)} nights, {pick(['breakfast included', 'sea view', 'double room'])}, check-in {pick(DAYS_EN)}.",
            lambda: f"Itinerary: day 1 {pick(CITIES_EN)} {pick(['old town', 'museum', 'food tour'])}, day 2 train to {pick(CITIES_EN)}.",
            lambda: f"Packing list: {', '.join(R.sample(['passport', 'charger', 'sunscreen', 'adapter', 'swimsuit', 'meds', 'headphones', 'jacket'], 4))}",
            lambda: f"Visa appointment on {pick(DAYS_EN)}, bring {pick(['bank statements', 'hotel booking', 'travel insurance', 'two photos'])}.",
            lambda: f"Our flight was {pick(['delayed', 'cancelled', 'rebooked'])}, {pick(['new gate C7', 'we might miss the connection', 'airline is arranging a hotel'])}.",
            lambda: f"Car rental at {pick(CITIES_EN)} airport, {num(3, 10)} days, {pick(['automatic', 'full insurance', 'unlimited mileage'])}.",
            lambda: f"Train tickets booked: {pick(CITIES_EN)} to {pick(CITIES_EN)}, seat {num(1, 80)}, coach {num(1, 12)}.",
            lambda: f"Things to see in {pick(CITIES_EN)}: {pick(['the castle', 'the old market', 'the cathedral', 'the waterfront'])} and {pick(['a day trip to the coast', 'the night market', 'the botanical garden'])}.",
            lambda: f"Boarding pass for {pick(NAMES_EN)}, seat {num(1, 40)}{pick('ABCDEF')}, boarding at {pick(TIMES)}.",
        ),
    },
    "health": {
        "tr": T(
            lambda: f"{pick(['Dahiliye', 'Diş', 'Göz', 'Kardiyoloji', 'Cildiye', 'Ortopedi'])} randevusu {pick(DAYS_TR)} {pick(TIMES)}, {pick(['Dr. ' + pick(NAMES_TR), 'MHRS üzerinden alındı', 'devlet hastanesi'])}.",
            lambda: f"İlaç: {pick(['Parol', 'antibiyotik', 'vitamin D', 'demir takviyesi', 'tansiyon ilacı'])} günde {num(1, 3)} kez, {pick(['tok karnına', 'aç karnına', 'yatmadan önce'])}.",
            lambda: f"{pick(['Ateşim', 'Başım', 'Boğazım', 'Sırtım', 'Midem'])} {pick(['çok ağrıyor', 'iki gündür geçmedi', 'yanıyor'])}, {pick(['doktora gitmem lazım', 'rapor alacağım', 'eczaneye uğrayacağım'])}.",
            lambda: f"Kan tahlili sonuçları: {pick(['B12 düşük', 'kolesterol yüksek', 'demir eksik', 'hepsi normal'])}, {pick(['kontrol 3 ay sonra', 'diyete dikkat', 'takviye önerildi'])}.",
            lambda: f"Bugün {num(3, 15)} bin adım attım, {pick(['30 dk yürüyüş', 'spor salonu', 'yoga', 'koşu'])} da yaptım.",
            lambda: f"{pick(['Diyetisyen', 'Fizyoterapist', 'Psikolog'])} seansı {pick(DAYS_TR)}, {pick(['su tüketimine dikkat', 'egzersizleri her gün yap', 'uyku düzenini koru'])}.",
            lambda: f"Aşı takvimi: {pick(['grip aşısı', 'tetanoz', 'hepatit B'])} {pick(['ekimde', 'bu ay', 'haftaya'])} yapılacak.",
            lambda: f"Tansiyon {num(10, 15)}/{num(6, 9)}, nabız {num(60, 100)}, şeker {num(80, 140)}.",
            lambda: f"{pick(['Alerjim', 'Migrenim', 'Uykusuzluğum', 'Bel fıtığım'])} yine başladı, {pick(['ilacı aldım', 'istirahat ediyorum', 'MR çekilecek'])}.",
            lambda: f"Eczaneden {pick(['reçeteli ilaç', 'ağrı kesici', 'termometre', 'maske'])} almayı unutma.",
        ),
        "en": T(
            lambda: f"{pick(['Dentist', 'GP', 'Eye doctor', 'Dermatologist', 'Physio'])} appointment {pick(DAYS_EN)} at {pick(TIMES)} with Dr. {pick(NAMES_EN)}.",
            lambda: f"Take {pick(['ibuprofen', 'antibiotics', 'vitamin D', 'iron supplements'])} {num(1, 3)}x daily {pick(['with food', 'before bed', 'on an empty stomach'])}.",
            lambda: f"I have a {pick(['fever', 'headache', 'sore throat', 'back pain', 'stomach ache'])} since {pick(DAYS_EN)}, {pick(['calling in sick', 'booking a doctor', 'going to the pharmacy'])}.",
            lambda: f"Blood test results: {pick(['vitamin B12 low', 'cholesterol high', 'iron deficiency', 'all normal'])}, follow-up in {num(1, 6)} months.",
            lambda: f"Workout: {pick(['5k run', '45 min gym', 'yoga', 'HIIT', 'swimming'])}, {num(3, 15)}k steps, {num(6, 9)}h sleep.",
            lambda: f"Therapy session {pick(DAYS_EN)}; remember to {pick(['drink more water', 'do the stretches', 'keep a sleep diary'])}.",
            lambda: f"Blood pressure {num(100, 150)}/{num(60, 95)}, heart rate {num(55, 100)} bpm.",
            lambda: f"Flu shot {pick(['booked', 'due', 'done'])} {pick(DAYS_EN)}; prescription refill at the pharmacy.",
            lambda: f"My {pick(['allergies', 'migraine', 'insomnia', 'knee'])} {pick(['flared up again', 'is getting better', 'needs an MRI'])}.",
            lambda: f"Meal plan for weight loss: {pick(['high protein', 'low carb', 'calorie deficit'])}, {num(1500, 2200)} kcal.",
        ),
    },
    "education": {
        "tr": T(
            lambda: f"{pick(['Matematik', 'Fizik', 'Kimya', 'Tarih', 'İngilizce', 'Biyoloji'])} {pick(['ödevi', 'vizesi', 'finali', 'quizi', 'projesi'])} {pick(DAYS_TR)} {pick(['teslim', 'yapılacak', 'saat ' + pick(TIMES) + "'da"])}.",
            lambda: f"Ders notu: {pick(['türev bir fonksiyonun değişim hızıdır', 'fotosentez ışık enerjisini kimyasal enerjiye çevirir', 'Osmanlı 1299da kuruldu', 'Newtonun ikinci yasası F = m·a'])}.",
            lambda: f"{pick(['YKS', 'KPSS', 'ALES', 'YDS', 'IELTS'])} için {pick(['deneme çözdüm', 'çalışma programı hazırladım', 'kursa yazıldım'])}, {pick(['netlerim arttı', 'hedef 80 puan', 'sınav haziranda'])}.",
            lambda: f"Hocam, {pick(['ödev teslim süresi', 'sınav konuları', 'ders kaynakları', 'proje kriterleri'])} hakkında bilgi verebilir misiniz?",
            lambda: f"{pick(['Ders programı', 'Ders saatleri'])}: {pick(DAYS_TR)} {pick(TIMES)} {pick(['Fizik', 'Edebiyat', 'Algoritmalar', 'İstatistik'])}, {pick(TIMES)} {pick(['Kimya', 'Tarih', 'Ekonomi'])}.",
            lambda: f"Tez danışmanımla {pick(DAYS_TR)} görüşeceğim, {pick(['literatür taraması', 'yöntem bölümü', 'sonuçlar'])} hazır olmalı.",
            lambda: f"Kütüphanede {pick(['grup çalışması', 'sessiz çalışma', 'kitap iadesi'])}; {pick(['ödünç aldığım kitap', 'makale listesi', 'kaynakça'])} {pick(['gecikti', 'hazır'])}.",
            lambda: f"Online kurs: {pick(['Python ile veri bilimi', 'İspanyolca A2', 'Excel ileri seviye', 'UX tasarım'])}, {num(2, 12)}. hafta, sertifika {pick(['alındı', 'yakında'])}.",
            lambda: f"Burs başvurusu için {pick(['transkript', 'niyet mektubu', 'referans mektubu'])} gerekiyor, son tarih {pick(DAYS_TR)}.",
            lambda: f"Kelime listesi: {', '.join(R.sample(['abandon', 'benefit', 'consider', 'determine', 'evidence', 'feature', 'generate', 'hypothesis'], 4))}",
        ),
        "en": T(
            lambda: f"{pick(['Math', 'Physics', 'Chemistry', 'History', 'Biology', 'Economics'])} {pick(['homework', 'midterm', 'final exam', 'quiz', 'essay'])} is due {pick(DAYS_EN)}.",
            lambda: f"Lecture notes: {pick(['a derivative measures rate of change', 'photosynthesis turns light into chemical energy', 'supply and demand set the price', 'F = ma is Newton’s second law'])}.",
            lambda: f"Studying for the {pick(['SAT', 'GRE', 'IELTS', 'TOEFL', 'bar exam'])}: {pick(['practice test today', 'study plan ready', 'signed up for a prep course'])}.",
            lambda: f"Dear Professor {pick(NAMES_EN)}, could I get an extension on the {pick(['assignment', 'lab report', 'term paper'])}?",
            lambda: f"Class schedule: {pick(DAYS_EN)} {pick(TIMES)} {pick(['Algorithms', 'Statistics', 'Literature', 'Organic Chemistry'])}, {pick(TIMES)} {pick(['Calculus', 'Philosophy', 'Linear Algebra'])}.",
            lambda: f"Thesis meeting with my supervisor {pick(DAYS_EN)}; {pick(['literature review', 'methods chapter', 'results'])} must be ready.",
            lambda: f"Online course: {pick(['Machine Learning', 'Spanish A2', 'Excel advanced', 'UX design'])}, week {num(2, 12)}, certificate {pick(['earned', 'pending'])}.",
            lambda: f"Scholarship application needs {pick(['transcripts', 'a personal statement', 'two references'])}, deadline {pick(DAYS_EN)}.",
            lambda: f"Vocabulary: {', '.join(R.sample(['ubiquitous', 'meticulous', 'ephemeral', 'ambiguous', 'pragmatic', 'resilient', 'eloquent', 'diligent'], 4))}",
            lambda: f"Study group in the library at {pick(TIMES)}, chapter {num(1, 15)} and the problem set.",
        ),
    },
    "tech": {
        "tr": T(
            lambda: f"{pick(['Sunucu', 'Veritabanı', 'Build', 'Deploy', 'CI pipeline'])} {pick(['çöktü', 'hata veriyor', 'yavaşladı', 'timeout veriyor'])}, {pick(['logları kontrol et', 'rollback yapalım', 'cache temizlendi', 'PR açtım'])}.",
            lambda: f"{pick(['React', 'Rust', 'Python', 'Docker', 'Kubernetes', 'Git'])} ile {pick(['bir hata aldım', 'bağımlılık çakışması var', 'derleme süresi uzadı', 'performans sorunu var'])}: {pick(['null pointer', 'borrow checker hatası', 'ModuleNotFoundError', 'port 8080 kullanımda'])}.",
            lambda: f"Bilgisayar {pick(['açılmıyor', 'çok ısınıyor', 'mavi ekran verdi', 'yavaşladı'])}, {pick(['RAM yükseltmesi', 'SSD değişimi', 'Windows güncellemesi', 'format'])} gerekebilir.",
            lambda: f"{pick(['API', 'Endpoint', 'Servis'])} {pick(['401 dönüyor', '500 hatası veriyor', 'JSON parse edemiyor'])}, {pick(['token süresi dolmuş olabilir', 'header eksik', 'CORS ayarı'])}.",
            lambda: f"Yeni {pick(['telefon', 'laptop', 'ekran kartı', 'monitör'])} için önerin var mı? {pick(['16 GB RAM', '144 Hz', 'RTX', 'OLED'])} olsun.",
            lambda: f"Wi-Fi {pick(['sürekli kopuyor', 'yavaş', 'şifresi değişti'])}, modemi {pick(['yeniden başlat', 'fabrika ayarlarına döndür'])}.",
            lambda: f"Kod incelemesi: {pick(['fonksiyonu ikiye böl', 'test ekle', 'değişken adını düzelt', 'hata yönetimi eksik'])}.",
            lambda: f"Sprintte {pick(['login sayfası', 'ödeme entegrasyonu', 'bildirim servisi', 'arama özelliği'])} geliştirildi, {pick(['birim testleri yazıldı', 'staginge alındı', 'merge bekliyor'])}.",
            lambda: f"Uygulama {pick(['Play Store', 'App Store', 'GitHub Releases'])}'a yüklendi, sürüm {num(1, 4)}.{num(0, 20)}.{num(0, 9)}.",
            lambda: f"{pick(['Yapay zeka', 'Makine öğrenmesi', 'LLM', 'Bulut'])} {pick(['modeli eğitiliyor', 'GPU kotası doldu', 'maliyeti arttı'])}.",
        ),
        "en": T(
            lambda: f"{pick(['The server', 'Production DB', 'The build', 'CI'])} is {pick(['down', 'failing', 'timing out', 'slow'])}; {pick(['check the logs', 'roll back the deploy', 'I opened a PR', 'restarted the pod'])}.",
            lambda: f"Getting {pick(['a segfault', 'a borrow checker error', 'ModuleNotFoundError', 'a CORS error', 'EADDRINUSE'])} when running {pick(['cargo build', 'npm start', 'pytest', 'docker compose up'])}.",
            lambda: f"The {pick(['API', 'endpoint', 'webhook'])} returns {pick(['401', '500', '404', 'malformed JSON'])} — {pick(['token expired?', 'missing header', 'wrong base URL'])}",
            lambda: f"My laptop {pick(['won’t boot', 'overheats', 'shows a blue screen', 'is slow'])}; maybe {pick(['more RAM', 'a new SSD', 'a driver update', 'a clean install'])}.",
            lambda: f"Code review: {pick(['split this function', 'add tests', 'rename the variable', 'handle the error case'])}.",
            lambda: f"Released v{num(1, 4)}.{num(0, 20)}.{num(0, 9)}: {pick(['dark mode', 'faster search', 'bug fixes', 'new settings page'])}.",
            lambda: f"Router keeps {pick(['dropping Wi-Fi', 'rebooting', 'losing DNS'])}, try {pick(['a firmware update', 'a factory reset', 'changing the channel'])}.",
            lambda: f"Should we use {pick(['Postgres', 'SQLite', 'Redis', 'Kafka'])} or {pick(['MongoDB', 'MySQL', 'RabbitMQ'])} for this service?",
            lambda: f"git {pick(['rebase', 'merge', 'cherry-pick'])} conflict in {pick(['main.rs', 'App.tsx', 'config.yaml', 'package.json'])}.",
            lambda: f"Training the {pick(['model', 'classifier', 'LLM fine-tune'])} on {pick(['GPU', 'TPU', 'the cluster'])}, loss {num(0, 2)}.{num(10, 99)}.",
        ),
    },
    "food": {
        "tr": T(
            lambda: f"Tarif: {pick(['mercimek çorbası', 'karnıyarık', 'menemen', 'fırında tavuk', 'kek', 'mantı'])} — {num(2, 4)} su bardağı {pick(['un', 'su', 'süt', 'mercimek'])}, {num(1, 3)} {pick(['soğan', 'yumurta', 'domates'])}, {pick(['tuz', 'karabiber', 'pul biber'])}.",
            lambda: f"Akşam yemeğine {pick(['pizza', 'döner', 'lahmacun', 'sushi', 'köfte', 'makarna'])} {pick(['söyleyelim mi', 'yapalım mı', 'nereden sipariş verelim'])}?",
            lambda: f"{pick(['Fırını', 'Ocağı'])} {num(160, 220)} dereceye ayarla, {num(15, 60)} dakika pişir.",
            lambda: f"{pick(['Kahvaltı', 'Öğle yemeği', 'Brunch'])} için {pick(['peynir', 'zeytin', 'simit', 'menemen', 'gözleme'])} {pick(['aldım', 'hazırladım', 'lazım'])}.",
            lambda: f"Restoran önerisi: {pick(CITIES)}'da {pick(['balık', 'kebap', 'meyhane', 'vegan', 'İtalyan'])} restoranı, {pick(['rezervasyon şart', 'fiyatlar uygun', 'manzarası güzel'])}.",
            lambda: f"Yemek siparişiniz {pick(['hazırlanıyor', 'yola çıktı', 'teslim edildi'])}: {pick(['2 adet hamburger', '1 büyük pizza', 'tavuk dürüm menü', 'çiğ köfte'])}.",
            lambda: f"{pick(['Pilav', 'Börek', 'Sarma', 'Baklava'])} yaparken {pick(['tereyağını', 'yufkayı', 'şerbeti', 'pirinci'])} {pick(['önce ısıt', 'iyice yıka', 'soğuk dök', 'ince aç'])}.",
            lambda: f"Bu hafta yemek planı: {', '.join(R.sample(['kuru fasulye', 'tavuk sote', 'zeytinyağlı', 'ızgara köfte', 'sebze çorbası', 'makarna', 'balık'], 3))}",
            lambda: f"Kahve {pick(['çekirdekleri', 'makinesi', 'demleme süresi'])}: {pick(['espresso 25 sn', 'filtre 4 dk', 'Türk kahvesi orta şekerli'])}.",
            lambda: f"Diyet tatlı: {pick(['yulaf', 'muz', 'hurma', 'kakao'])} ve {pick(['yoğurt', 'fındık', 'tarçın'])} ile şekersiz.",
        ),
        "en": T(
            lambda: f"Recipe: {pick(['banana bread', 'lentil soup', 'chicken curry', 'pancakes', 'lasagna'])} — {num(1, 3)} cups {pick(['flour', 'milk', 'stock', 'rice'])}, {num(1, 4)} {pick(['eggs', 'onions', 'cloves of garlic'])}, a pinch of {pick(['salt', 'cumin', 'paprika'])}.",
            lambda: f"Preheat the oven to {num(320, 450)}°F and bake for {num(15, 60)} minutes.",
            lambda: f"Dinner tonight: {pick(['pizza', 'tacos', 'sushi', 'pasta', 'burgers', 'ramen'])}? {pick(['I can cook', 'let’s order in', 'there’s a new place nearby'])}",
            lambda: f"Restaurant rec in {pick(CITIES_EN)}: {pick(['seafood', 'Italian', 'vegan', 'steakhouse', 'tapas'])}, {pick(['book ahead', 'great value', 'amazing view'])}.",
            lambda: f"Your food order is {pick(['being prepared', 'on the way', 'delivered'])}: {pick(['2 burgers', '1 large pizza', 'pad thai', 'a burrito bowl'])}.",
            lambda: f"Meal prep: {', '.join(R.sample(['chicken and rice', 'veggie stir fry', 'overnight oats', 'quinoa salad', 'chili', 'roast vegetables'], 3))}",
            lambda: f"Coffee: {pick(['espresso 25 s', 'pour-over 3 min', 'cold brew 12 h'])}, {pick(['oat milk', 'no sugar', 'double shot'])}.",
            lambda: f"Brunch at {pick(TIMES)}: {pick(['eggs benedict', 'avocado toast', 'pancakes'])} and {pick(['mimosas', 'fresh juice', 'coffee'])}.",
            lambda: f"Whisk the {pick(['eggs', 'cream', 'batter'])} until {pick(['fluffy', 'smooth', 'stiff peaks form'])}, then fold in the {pick(['flour', 'chocolate', 'berries'])}.",
            lambda: f"Allergy note: {pick(['no nuts', 'gluten free', 'dairy free', 'vegetarian'])} for {pick(NAMES_EN)} at dinner.",
        ),
    },
    "news": {
        "tr": T(
            lambda: f"Son dakika: {pick(['Merkez Bankası faizi', 'Meclis yeni yasayı', 'Bakanlık yeni düzenlemeyi', 'Hükümet asgari ücreti'])} {pick(['açıkladı', 'onayladı', 'duyurdu'])}.",
            lambda: f"{pick(CITIES)}'da {pick(['deprem', 'sel', 'orman yangını', 'kar fırtınası'])}: {pick(['AFAD açıklama yaptı', 'okullar tatil edildi', 'ekipler bölgede'])}.",
            lambda: f"{pick(['Galatasaray', 'Fenerbahçe', 'Beşiktaş', 'Milli takım', 'Trabzonspor'])} {pick(['deplasmanda', 'evinde', 'uzatmalarda'])} {num(0, 4)}-{num(0, 4)} {pick(['kazandı', 'berabere kaldı', 'kaybetti'])}.",
            lambda: f"{pick(['Seçim', 'Referandum', 'Zirve', 'Kabine toplantısı'])} sonrası {pick(['açıklama', 'kritik karar', 'yeni atamalar'])} bekleniyor.",
            lambda: f"Meteoroloji uyardı: {pick(['yarın', 'hafta sonu', 'pazartesi'])} {pick(['kuvvetli yağış', 'fırtına', 'sıcak hava dalgası', 'kar'])} bekleniyor.",
            lambda: f"Enflasyon {pick(['yüzde', '%'])}{num(20, 70)} olarak açıklandı; {pick(['ekonomistler yorumladı', 'piyasalar tepki verdi'])}.",
            lambda: f"{pick(['NASA', 'TÜBİTAK', 'Bilim insanları', 'WHO'])} {pick(['yeni bir keşif', 'önemli bir rapor', 'aşı çalışması', 'uzay görevi'])} {pick(['duyurdu', 'yayımladı'])}.",
            lambda: f"Haber: {pick(['trafik kazası', 'protesto', 'grev', 'açılış töreni'])} {pick(CITIES)}'da {pick(['dün', 'bu sabah', 'akşam saatlerinde'])} yaşandı.",
            lambda: f"{pick(['ABD', 'AB', 'Almanya', 'Çin', 'Rusya'])} {pick(['yaptırım kararı aldı', 'yeni ticaret anlaşması imzaladı', 'seçime gidiyor'])}.",
            lambda: f"Köşe yazısı: {pick(['Ekonomide yeni dönem', 'Eğitim reformu tartışması', 'İklim krizi ve biz', 'Gençlerin işsizliği'])}",
        ),
        "en": T(
            lambda: f"Breaking: {pick(['the Fed', 'Parliament', 'the Supreme Court', 'the government'])} {pick(['raised interest rates', 'passed the bill', 'announced new rules', 'struck down the law'])}.",
            lambda: f"{pick(['Earthquake', 'Floods', 'Wildfires', 'A heatwave'])} hit {pick(CITIES_EN)}; {pick(['thousands evacuated', 'schools closed', 'rescue teams deployed'])}.",
            lambda: f"{pick(['Arsenal', 'Real Madrid', 'The Lakers', 'Team USA', 'Bayern'])} {pick(['beat', 'drew with', 'lost to'])} {pick(['Chelsea', 'Barcelona', 'the Celtics', 'Japan', 'Dortmund'])} {num(0, 4)}-{num(0, 4)}.",
            lambda: f"Election results: {pick(['turnout hit a record', 'a runoff is expected', 'the incumbent conceded'])}.",
            lambda: f"Inflation {pick(['rose', 'fell', 'held steady'])} to {num(2, 9)}.{num(0, 9)}% in {pick(['March', 'June', 'October'])}, {pick(['analysts say', 'markets reacted'])}.",
            lambda: f"{pick(['NASA', 'Scientists', 'The WHO', 'Researchers'])} {pick(['announced a discovery', 'published a report', 'launched a mission'])} on {pick(['climate change', 'Mars', 'a new vaccine', 'deep-sea life'])}.",
            lambda: f"Weather alert: {pick(['heavy rain', 'storms', 'snow', 'extreme heat'])} expected {pick(DAYS_EN)}.",
            lambda: f"Opinion: {pick(['Why housing is unaffordable', 'The future of remote work', 'What the summit means', 'AI and jobs'])}",
            lambda: f"{pick(['The EU', 'China', 'The US', 'Germany'])} {pick(['imposed sanctions', 'signed a trade deal', 'called an election'])} {pick(['on Tuesday', 'this week', 'overnight'])}.",
            lambda: f"Local news: {pick(['a new bridge opened', 'a strike shut the metro', 'a protest downtown', 'a fire at the warehouse'])} in {pick(CITIES_EN)}.",
        ),
    },
    "personal": {
        "tr": T(
            lambda: f"{pick(['Canım', 'Annecim', 'Kanka', 'Hayatım', 'Abi'])}, {pick(['akşam eve geç geleceğim', 'nasılsın, özledim', 'doğum günün kutlu olsun', 'yarın kahve içelim mi'])} {pick(['❤️', '😊', '', '!'])}",
            lambda: f"{pick(['Doğum günün kutlu olsun', 'İyi ki doğdun', 'Geçmiş olsun', 'Tebrikler', 'Başın sağ olsun'])} {pick(NAMES_TR)}, {pick(['nice mutlu yıllara', 'en kısa zamanda iyileşmeni dilerim', 'çok sevindim', 'yanındayız'])}.",
            lambda: f"Hafta sonu {pick(['pikniğe', 'sinemaya', 'kahvaltıya', 'maça', 'konsere'])} gidelim mi? {pick(NAMES_TR)} de gelir.",
            lambda: f"Eve gelirken {pick(['ekmek', 'süt', 'meyve'])} alır mısın, {pick(['ben yemeği yapıyorum', 'çocuklar uyudu', 'anahtar paspasın altında'])}.",
            lambda: f"Bugün çok {pick(['yorgunum', 'mutluyum', 'sıkıldım', 'stresliyim'])}, {pick(['biraz konuşalım mı', 'akşam ararım', 'erken yatacağım'])}.",
            lambda: f"{pick(NAMES_TR)}'nin düğünü {pick(DAYS_TR)}, {pick(['hediye ne alalım', 'ne giyeceğim bilmiyorum', 'beraber gidelim'])}.",
            lambda: f"Sevgili {pick(NAMES_TR)}, {pick(['mektubunu aldım', 'seni çok özledim', 'teşekkür ederim her şey için'])}.",
            lambda: f"Günlük: bugün {pick(['annemle konuştum', 'eski bir arkadaşla karşılaştım', 'parka gittim', 'kitap okudum'])}, {pick(['güzel bir gündü', 'biraz hüzünlüydü', 'kendimi iyi hissettim'])}.",
            lambda: f"Aileyle {pick(['bayram', 'yılbaşı', 'pazar kahvaltısı'])} planı: {pick(['babaannemde', 'bizde', 'teyzemlerde'])} toplanıyoruz.",
            lambda: f"Çocukların {pick(['veli toplantısı', 'doğum günü partisi', 'yüzme dersi'])} {pick(DAYS_TR)}, {pick(['ben götürürüm', 'sen alır mısın'])}.",
        ),
        "en": T(
            lambda: f"{pick(['Hey babe', 'Hi mom', 'Hey bro', 'Love you', 'Hey'])}, {pick(['I’ll be home late', 'miss you', 'happy birthday', 'coffee tomorrow?'])} {pick(['❤️', '😊', '', '!'])}",
            lambda: f"{pick(['Happy birthday', 'Congrats', 'Get well soon', 'So sorry for your loss'])} {pick(NAMES_EN)}! {pick(['Have an amazing day', 'Thinking of you', 'So proud of you'])}.",
            lambda: f"Want to {pick(['grab dinner', 'see a movie', 'go hiking', 'watch the game'])} this weekend? {pick(NAMES_EN)} is coming too.",
            lambda: f"Can you pick up {pick(['bread', 'milk', 'the kids'])} on your way home? {pick(['Dinner’s almost ready', 'Key is under the mat', 'Thanks love'])}",
            lambda: f"Feeling {pick(['tired', 'happy', 'bored', 'stressed'])} today, {pick(['can we talk later?', 'call me tonight', 'going to bed early'])}",
            lambda: f"{pick(NAMES_EN)}'s wedding is on {pick(DAYS_EN)} — {pick(['what should we gift?', 'what are you wearing?', 'let’s go together'])}",
            lambda: f"Dear {pick(NAMES_EN)}, {pick(['thank you for everything', 'I got your letter', 'I miss you so much'])}.",
            lambda: f"Journal: today I {pick(['called my mom', 'ran into an old friend', 'went to the park', 'finished a book'])}, {pick(['it was a good day', 'felt a bit low', 'felt grateful'])}.",
            lambda: f"Family plans for {pick(['Thanksgiving', 'Christmas', 'Sunday brunch'])}: {pick(['at grandma’s', 'at our place', 'at my sister’s'])}.",
            lambda: f"Kids’ {pick(['parent-teacher meeting', 'birthday party', 'swim class'])} is {pick(DAYS_EN)}, {pick(['I’ll drive', 'can you pick them up?'])}",
        ),
    },
}

# --- Konu sözcükleri ------------------------------------------------------
# Şablonlar cümle kalıbını ezberletir; bu sözcükler konudan bağımsız kalıplara
# yerleştirilir, böylece model kalıba değil sözcüğe bakmayı öğrenir.

LEX = {
    "work": {
        "tr": "toplantı müdür patron mesai iş yeri ofis müşteri teklif sözleşme rapor sunum proje ekip yönetici çalışan maaş zam terfi izin istifa işe alım mülakat özgeçmiş CV İK insan kaynakları departman şirket kurum firma iş arkadaşı stajyer vardiya fazla mesai performans hedef KPI bütçe onay imza teslim tarihi deadline gündem tutanak e-posta toplantı odası vardiya amir ekip lideri satış pazarlama müşteri temsilcisi iş ilanı işveren bordro sigorta SGK uzaktan çalışma hibrit iş seyahati yönetim kurulu strateji çeyrek yıllık plan iş akışı görev ataması".split(),
        "en": "meeting manager boss office client proposal contract report presentation project team employee colleague coworker salary raise promotion leave resignation hiring interview resume CV HR department company firm intern shift overtime performance review target KPI budget approval deadline agenda minutes stakeholder quarterly roadmap sprint standup onboarding payroll benefits remote hybrid business trip board strategy workflow task assignment invoice approval workplace career job offer recruiter".split(),
    },
    "shopping": {
        "tr": "sipariş kargo teslimat iade değişim sepet indirim kampanya kupon fiyat ucuz pahalı ürün beden numara renk mağaza market alışveriş fatura fişi garanti stok tükendi ödeme kapıda ödeme taksit kredi kartıyla satıcı mağaza yorumu puan Trendyol Hepsiburada Amazon Getir Migros A101 BİM Şok outlet AVM vitrin kasa poşet ayakkabı mont elbise pantolon tişört çanta kulaklık telefon kılıfı şarj aleti beyaz eşya mobilya koli takip numarası kurye paket".split(),
        "en": "order shipping delivery return exchange cart checkout discount sale coupon promo price cheap expensive product size colour store shop mall grocery receipt warranty stock sold out payment installment seller review rating Amazon eBay Etsy IKEA Walmart Target outlet cashier bag shoes jacket dress jeans t-shirt handbag headphones phone case charger appliance furniture package tracking number courier parcel wishlist refund".split(),
    },
    "finance": {
        "tr": "banka hesap bakiye havale EFT IBAN kredi kartı ekstre borç alacak faiz kredi taksit vade mevduat birikim tasarruf yatırım borsa hisse fon altın döviz dolar euro kur bitcoin kripto portföy temettü vergi beyanname KDV gelir gider bütçe kira aidat fatura elektrik faturası doğalgaz faturası maaş emeklilik BES sigorta poliçe muhasebe muhasebeci mali müşavir nakit ATM para çekme harcama enflasyon zam ödeme planı icra kredi notu limit".split(),
        "en": "bank account balance transfer wire credit card statement debt loan interest mortgage installment savings deposit investment stocks shares fund gold currency dollar euro exchange rate bitcoin crypto portfolio dividend tax return VAT income expense budget rent bill utility salary pension retirement 401k insurance policy accounting accountant cash ATM withdrawal spending inflation payment plan credit score limit refund venmo paypal".split(),
    },
    "travel": {
        "tr": "uçuş uçak bilet havalimanı havaalanı rötar kapı biniş kartı check-in bagaj valiz pasaport vize otel rezervasyon pansiyon hostel tatil gezi seyahat tur rehber müze plaj deniz kamp otobüs terminali tren garı feribot araç kiralama yol haritası rota konaklama oda kahvaltı dahil yurtdışı yurtiçi gümrük döviz bürosu turist manzara kayak merkezi tatil köyü transfer aktarma dönüş bileti gidiş dönüş kalkış varış".split(),
        "en": "flight plane ticket airport delay gate boarding pass check-in baggage luggage suitcase passport visa hotel booking reservation hostel airbnb vacation holiday trip travel tour guide museum beach camping bus station train station ferry car rental itinerary route accommodation room breakfast abroad customs tourist sightseeing ski resort layover connection return ticket departure arrival jet lag".split(),
    },
    "health": {
        "tr": "doktor hastane klinik muayene randevu ilaç reçete eczane tahlil kan testi röntgen MR tomografi ameliyat tedavi ağrı ateş grip öksürük nezle alerji migren tansiyon şeker hastalığı kolesterol vitamin takviye diyet kilo spor egzersiz yürüyüş koşu yoga uyku stres kaygı psikolog terapi fizik tedavi diş hekimi dişçi göz doktoru aşı hemşire acil servis sağlık raporu istirahat bağışıklık enfeksiyon antibiyotik hamilelik bebek kontrolü".split(),
        "en": "doctor hospital clinic checkup appointment medicine medication prescription pharmacy blood test x-ray MRI scan surgery treatment pain fever flu cough cold allergy migraine blood pressure diabetes cholesterol vitamin supplement diet weight gym exercise workout run yoga sleep stress anxiety therapist therapy physio dentist optometrist vaccine nurse ER emergency sick note rest immune infection antibiotics pregnancy symptoms".split(),
    },
    "education": {
        "tr": "okul üniversite fakülte ders sınav vize final quiz ödev proje not karne transkript öğretmen hoca öğrenci sınıf dönem yarıyıl müfredat ders programı kütüphane kitap makale tez danışman yüksek lisans doktora lise ortaokul YKS KPSS ALES YDS IELTS TOEFL kurs sertifika eğitim burs mezuniyet diploma kayıt yaz okulu matematik fizik kimya biyoloji tarih edebiyat İngilizce dil öğrenmek çalışma programı deneme sınavı".split(),
        "en": "school university college course class exam midterm final quiz homework assignment grade GPA transcript teacher professor student classroom semester term syllabus schedule library textbook paper thesis supervisor masters PhD high school SAT GRE IELTS TOEFL tuition scholarship graduation diploma enrollment lecture seminar tutor study notes math physics chemistry biology history literature essay study group flashcards".split(),
    },
    "tech": {
        "tr": "bilgisayar laptop yazılım donanım kod program uygulama sunucu veritabanı API hata bug güncelleme sürüm derleme Git GitHub Python Rust JavaScript TypeScript Java C# SQL Docker Kubernetes Linux Windows macOS Android iOS internet Wi-Fi modem router şifre sıfırlama işlemci ekran kartı RAM SSD disk bulut yapay zeka makine öğrenmesi algoritma frontend backend deploy test terminal komut satırı eklenti tarayıcı virüs antivirüs yedekleme sürücü klavye fare".split(),
        "en": "computer laptop software hardware code program app server database API error bug update version build compile Git GitHub Python Rust JavaScript TypeScript Java C# SQL Docker Kubernetes Linux Windows macOS Android iOS internet Wi-Fi router password reset CPU GPU RAM SSD disk cloud AI machine learning algorithm frontend backend deploy test terminal command line plugin browser virus backup driver keyboard mouse stack trace exception refactor pull request".split(),
    },
    "food": {
        "tr": "yemek tarif mutfak fırın tencere tava pişirmek kızartmak haşlamak doğramak un şeker tuz yağ tereyağı zeytinyağı soğan sarımsak domates biber patates pirinç bulgur makarna et tavuk balık köfte kebap döner lahmacun pide pizza hamburger sushi çorba salata tatlı baklava kek kurabiye kahvaltı öğle yemeği akşam yemeği restoran kafe rezervasyon menü garson hesap paket servis yemek siparişi çay kahve meyve sebze vegan vejetaryen baharat".split(),
        "en": "food recipe kitchen oven pot pan cook bake fry boil chop flour sugar salt oil butter olive oil onion garlic tomato pepper potato rice pasta noodles meat chicken fish beef steak burger pizza sushi tacos soup salad dessert cake cookies breakfast lunch dinner restaurant cafe menu waiter takeout delivery tea coffee fruit vegetables vegan vegetarian spices snack brunch grill bbq".split(),
    },
    "news": {
        "tr": "son dakika haber gazete manşet açıklama bakan bakanlık meclis hükümet cumhurbaşkanı başbakan seçim oy anket muhalefet parti yasa kanun yönetmelik Resmi Gazete mahkeme karar dava tutuklama deprem sel yangın kaza afet AFAD meteoroloji uyarı ekonomi enflasyon işsizlik Merkez Bankası faiz kararı borsa savaş barış ateşkes zirve diplomasi büyükelçi protesto grev maç gol şampiyonluk transfer lig milli takım olimpiyat".split(),
        "en": "breaking news headline newspaper statement minister ministry parliament government president prime minister election vote poll opposition party law bill regulation court ruling lawsuit arrest earthquake flood wildfire crash disaster weather warning economy inflation unemployment central bank interest rate decision stock market war peace ceasefire summit diplomacy ambassador protest strike match goal championship transfer league national team olympics".split(),
    },
    "personal": {
        "tr": "canım aşkım sevgilim annem babam kardeşim abla abi teyze dayı amca hala kuzen babaanne anneanne dede kanka arkadaşım dostum özledim seviyorum doğum günü yıldönümü düğün nişan bayram yılbaşı hediye sürpriz parti tebrikler geçmiş olsun başın sağ olsun iyi ki varsın görüşelim buluşalım kahve içelim akşam ararım nasılsın naber çocuklar bebek evlilik aile ziyareti komşu ev arkadaşı sarılmak teşekkür ederim canım".split(),
        "en": "babe honey darling sweetheart mom dad sister brother aunt uncle cousin grandma grandpa bestie buddy bro dude miss you love you birthday anniversary wedding engagement holiday christmas gift surprise party congrats get well soon condolences hang out catch up coffee call you later how are you kids baby marriage family visit neighbor roommate hugs thank you so much".split(),
    },
}

# Ek sözcükler: aynı konuların günlük dildeki başka sözcükleri.
MORE = {
    "work": {
        "tr": "rapor yazmak sunum hazırlamak müşteriye dönüş yapmak toplantı ertelendi toplantı iptal yöneticim ekip toplantısı iş görüşmesi işten çıkarma sözleşme yenileme performans görüşmesi yıllık izin hastalık izni mesai saatleri ofise gitmek evden çalışmak Teams Zoom Slack Jira Excel tablosu proje planı iş takvimi şirket politikası çalışma arkadaşı müdürüm genel müdür satış hedefi ciro müşteri şikayeti tedarikçi ihale sipariş onayı iş teklifi işe başlamak işten ayrılmak kariyer yükselmek".split(),
        "en": "write the report prepare slides follow up with the client meeting postponed meeting cancelled my manager team meeting job interview layoffs contract renewal annual review vacation days sick leave office hours commute work from home Teams Zoom Slack Jira spreadsheet project plan calendar invite company policy my boss CEO sales target revenue customer complaint supplier tender purchase order job offer first day quit notice period career growth".split(),
    },
    "shopping": {
        "tr": "sepete ekledim satın aldım siparişim gelmedi kargo gecikti iade kodu iade kargosu para iadesi ürün kusurlu yanlış ürün geldi beden değişimi indirimli fiyat kampanyalı ürün ücretsiz kargo hızlı teslimat kapıya teslim market listesi pazar alışverişi süpermarket manav kasap fırın ekmek deterjan şampuan diş macunu bebek bezi elektronik mağaza telefon almak laptop almak hediye almak mağaza saatleri online alışveriş sanal mağaza".split(),
        "en": "added to cart bought my order never arrived shipping delayed return label return shipping money back defective wrong item size exchange discounted price on sale free shipping next day delivery doorstep grocery list farmers market supermarket butcher bakery bread detergent shampoo toothpaste diapers electronics store buy a phone buy a laptop buy a gift store hours online shopping marketplace".split(),
    },
    "finance": {
        "tr": "para gönderdim para yatırdım hesaba yattı hesaptan çekildi kart borcu asgari ödeme son ödeme tarihi kredi çektim kredi başvurusu konut kredisi taşıt kredisi faiz oranı döviz kuru dolar yükseldi altın fiyatı borsa düştü hisse aldım fon getirisi birikim hesabı vadeli hesap kumbara harcama tablosu aylık bütçe masraf fatura ödemesi otomatik ödeme vergi borcu vergi iadesi muhasebe kaydı mali tablo bilanço kâr zarar".split(),
        "en": "sent money deposited money landed in my account withdrawn card balance minimum payment due date took a loan loan application home loan car loan interest rate exchange rate dollar rose gold price market dropped bought shares fund returns savings account term deposit piggy bank spending sheet monthly budget expenses bill payment autopay tax owed tax refund bookkeeping financial statements balance sheet profit loss net worth".split(),
    },
    "travel": {
        "tr": "uçak bileti aldım uçuş saati bagaj hakkı el bagajı koltuk seçimi online check-in pasaport kontrolü vize randevusu otel odası otele giriş otelden çıkış rezervasyon iptali tatil planı yaz tatili kış tatili hafta sonu kaçamağı balayı gezilecek yerler şehir turu tekne turu kiralık araba benzin istasyonu otoyol harita navigasyon yol tarifi yolculuk seyahat sigortası döviz bozdurma turistik yerler sahil kayak dağ evi kamp alanı".split(),
        "en": "bought plane tickets flight time baggage allowance carry-on seat selection online check-in passport control visa appointment hotel room check in check out cancel reservation vacation plan summer holiday winter break weekend getaway honeymoon places to visit city tour boat tour rental car gas station highway map navigation directions road trip travel insurance currency exchange tourist spots seaside ski cabin campsite".split(),
    },
    "health": {
        "tr": "başım ağrıyor midem bulanıyor boğazım ağrıyor ateşim var hastayım doktora gittim randevu aldım ilacımı içtim reçete yazdı tahlil sonuçları tansiyonum yüksek şekerim düştü kalp kontrolü diş ağrısı diş çekimi gözlük lens kilo verdim kilo aldım spor salonuna gittim koşuya çıktım uykusuzluk yorgunluk depresyon panik atak terapiye başladım fizyoterapi sakatlık kırık bel ağrısı boyun fıtığı hamileyim bebek doktoru aşı oldum".split(),
        "en": "my head hurts feel nauseous sore throat I have a fever I'm sick went to the doctor booked an appointment took my meds prescribed test results high blood pressure low blood sugar heart checkup toothache tooth extraction glasses contacts lost weight gained weight went to the gym went for a run insomnia fatigue depression panic attack started therapy physio injury broken arm back pain neck pain pregnant pediatrician got vaccinated".split(),
    },
    "education": {
        "tr": "derse geç kaldım sınavdan kaldım sınavı geçtim notum düştü ödevimi yaptım ödev teslimi proje ödevi sunum ödevi grup ödevi hocaya mail attım ders notları ders kitabı çalışma kağıdı formül konu tekrarı soru bankası deneme sınavı dershane özel ders kurs kaydı üniversite sınavı tercih dönemi yatay geçiş çift anadal staj zorunlu ders seçmeli ders devamsızlık sınıf arkadaşı okul servisi veli toplantısı karne günü mezuniyet töreni".split(),
        "en": "late for class failed the exam passed the exam my grade dropped did my homework homework due group project class presentation emailed the professor lecture notes textbook worksheet formula revision question bank practice test cram school private tutoring course registration entrance exam applications transfer credits double major internship required course elective attendance classmate school bus parent teacher conference report card graduation ceremony".split(),
    },
    "tech": {
        "tr": "program çöktü uygulama açılmıyor ekran dondu bilgisayar kasıyor internet yok şifremi unuttum hesabım kilitlendi güncelleme yükleniyor driver kurulumu yazıcı çalışmıyor bluetooth bağlanmıyor telefonum yavaş depolama dolu yedek almak format atmak işletim sistemi kurulum hata mesajı hata kodu log dosyası kod yazmak fonksiyon değişken döngü sınıf nesne veritabanı sorgusu tablo kolon sunucu yanıt vermiyor web sitesi açılmıyor alan adı hosting SSL sertifikası".split(),
        "en": "program crashed app won't open screen froze computer is lagging no internet forgot my password account locked update installing driver install printer not working bluetooth won't connect phone is slow storage full make a backup reinstall operating system setup error message error code log file write code function variable loop class object database query table column server not responding website down domain hosting SSL certificate null undefined npm cargo pip".split(),
    },
    "food": {
        "tr": "akşam ne yiyelim acıktım yemek yaptım yemek söyledim yemek siparişi verdim yemek tarifi malzeme listesi fırında pişir ocakta kaynat tavada kızart doğra karıştır servis et afiyet olsun tatlı krizi çikolata dondurma börek poğaça simit menemen sucuklu yumurta mantı karnıyarık mercimek çorbası pilav kuru fasulye etli yemek zeytinyağlı salata sos ketçap mayonez restorana gidelim masa ayırt hesabı böl bahşiş vegan menü glutensiz".split(),
        "en": "what's for dinner I'm hungry cooked dinner ordered food placed a food order recipe ingredients list bake in the oven bring to a boil fry in a pan chop stir serve enjoy your meal sugar craving chocolate ice cream pastry bagel scrambled eggs dumplings curry lentil soup fried rice stew roast salad dressing ketchup mayo let's go to a restaurant book a table split the bill tip vegan menu gluten free".split(),
    },
    "news": {
        "tr": "gündem son gelişmeler açıklama yaptı basın toplantısı haber bülteni muhabir canlı yayın seçim sonuçları oy oranı milletvekili belediye başkanı bakan istifa etti kabine değişikliği yeni yasa vergi düzenlemesi asgari ücret açıklandı zam geldi akaryakıt zammı deprem oldu sel felaketi orman yangını trafik kazası can kaybı yaralı tahliye kurtarma ekipleri dış haberler savaş bölgesi uluslararası anlaşma ekonomi haberleri spor haberleri maç sonucu skor".split(),
        "en": "current events latest developments made a statement press conference news bulletin reporter live coverage election results vote share lawmaker mayor minister resigned cabinet reshuffle new law tax reform minimum wage announced price hike fuel prices earthquake hit flooding wildfire car accident death toll injured evacuation rescue teams world news war zone international agreement business news sports news final score".split(),
    },
    "personal": {
        "tr": "seni çok özledim seni seviyorum iyi geceler günaydın canım nasılsın iyi misin ne yapıyorsun neredesin eve geldim yoldayım geç kalacağım bekle beni akşam yemeğe gel bizim eve gel hafta sonu buluşalım doğum günün kutlu olsun iyi ki doğdun yeni yılın kutlu olsun bayramın kutlu olsun çok teşekkür ederim kusura bakma özür dilerim çok üzüldüm sana sarılmak istiyorum annemi aradım babamla konuştum kardeşimle kavga ettim arkadaşımla barıştım".split(),
        "en": "I miss you so much I love you good night good morning sweetie how are you are you ok what are you up to where are you I'm home on my way running late wait for me come over for dinner let's meet this weekend happy birthday happy new year merry christmas thank you so much sorry about that I apologize I'm so sad want to hug you called my mom talked to my dad fought with my brother made up with my friend".split(),
    },
}
for _t, _langs in MORE.items():
    for _lang, _words in _langs.items():
        LEX[_t][_lang] = LEX[_t][_lang] + _words
# Geniş sözlük: her konu için yaklaşık 80 TR + 80 EN sözcük/öbek (tools/train/topic_lexicon.json).
for _t, _langs in json.load(open(Path(__file__).with_name("topic_lexicon.json"), encoding="utf-8")).items():
    for _lang, _words in _langs.items():
        LEX[_t][_lang] = LEX[_t][_lang] + _words

# Öbekler split() ile tek tek sözcüklere ayrılır; kalıplar onları rastgele birleştirir.


FRAMES = {
    "tr": [
        "{a}", "{a} {b}", "{a}, {b} ve {c}", "{a} konusunu yarın konuşalım", "{a} için {b} lazım", "Bugün {a} ile uğraştım, {b} de var",
        "{a} hakkında ne düşünüyorsun?", "Not: {a}", "{a} - {b}", "{a} ile ilgili bir sorum var", "Unutma: {a} ve {b}", "{a} işini hallettin mi?",
        "{a} {b} {c}", "Şu {a} meselesi ne oldu?", "{a} yüzünden {b} gecikti", "{a}? {b}?", "Yarın {a}, sonra {b}", "{a} ile {b} arasında kaldım",
        "Merhaba, {a} {b}", "{a} {b}, haber ver", "Hatırlatma: {a}", "Bunu oku: {a} {b} {c}", "{a} {b} {c} {a}", "Az önce {a} {b}",
        "{a}... {b}", "Bakar mısın: {a}", "{a} {b} lütfen", "Ya {a} ya {b}", "Bu akşam {a}", "{a} meselesini halledelim, {b} de beklesin",
    ],
    "en": [
        "{a}", "{a} {b}", "{a}, {b} and {c}", "let's talk about the {a} tomorrow", "need {b} for the {a}", "busy with {a} today, also {b}",
        "what do you think about the {a}?", "Note: {a}", "{a} - {b}", "quick question about {a}", "Don't forget: {a} and {b}", "did you sort out the {a}?",
        "{a} {b} {c}", "any update on the {a}?", "{b} got delayed because of the {a}", "{a}? {b}?", "tomorrow {a}, then {b}", "torn between {a} and {b}",
        "Hi, {a} {b}", "{a} {b}, let me know", "Reminder: {a}", "read this: {a} {b} {c}", "{a} {b} {c} {a}", "just now {a} {b}",
        "{a}... {b}", "can you check: {a}", "{a} {b} please", "either {a} or {b}", "tonight {a}", "let's sort out {a} first, {b} can wait",
    ],
}


def lexical(topic, lang):
    words = LEX[topic][lang]
    return vary(pick(FRAMES[lang]).format(a=pick(words), b=pick(words), c=pick(words)))


# --- Türkçe istem (prompt) şablonları ------------------------------------

PROMPT_TR = [
    lambda: f"Sen deneyimli bir {pick(['yazılım mühendisi', 'pazarlama uzmanı', 'öğretmen', 'diyetisyen', 'avukat', 'finans danışmanı', 'seyahat rehberi'])}sin. {pick(['Bana adım adım açıkla', 'Kısa ve net cevap ver', 'Madde madde yaz', 'Örneklerle anlat'])}: {pick(['bu konuyu', 'aşağıdaki metni', 'şu problemi'])}.",
    lambda: f"Aşağıdaki metni {pick(['özetle', 'İngilizceye çevir', 'daha resmi bir dille yeniden yaz', 'yazım hatalarını düzelt', 'madde madde listele'])}{pick([':', ', en fazla 3 cümle:', ' ve tonunu koru:'])}",
    lambda: f"Bana {pick(['bir blog yazısı', 'bir LinkedIn gönderisi', 'bir e-posta taslağı', 'bir şiir', 'bir ürün açıklaması', 'bir hikaye'])} yaz. Konu: {pick(['yapay zeka', 'sağlıklı beslenme', 'uzaktan çalışma', 'yeni ürünümüz', 'seyahat'])}. {pick(['Samimi bir dil kullan.', 'En fazla 200 kelime olsun.', 'Başlık da öner.'])}",
    lambda: f"{pick(['Python', 'JavaScript', 'Rust', 'SQL'])} ile {pick(['bir listeyi sıralayan', 'CSV dosyasını okuyan', 'e-posta adresini doğrulayan', 'en çok satan ürünü bulan'])} bir {pick(['fonksiyon', 'sorgu', 'betik'])} yaz ve kodu açıkla.",
    lambda: f"{pick(['Şu kodu', 'Bu hatayı', 'Aşağıdaki fonksiyonu'])} {pick(['açıkla', 'düzelt', 'optimize et', 'test et'])}, {pick(['nedenini de yaz', 'adım adım düşün', 'sadece kodu ver'])}.",
    lambda: f"{num(3, 10)} maddelik bir {pick(['plan', 'liste', 'kontrol listesi', 'yol haritası'])} hazırla: {pick(['kilo vermek için', 'İngilizce öğrenmek için', 'startup kurmak için', 'İtalya gezisi için', 'sınava hazırlanmak için'])}.",
    lambda: f"Bir {pick(['iş görüşmesi', 'müşteri toplantısı', 'maaş pazarlığı'])} için rol yapalım. Sen {pick(['işe alım uzmanı', 'müşteri', 'yönetici'])} ol, bana sorular sor.",
    lambda: f"{pick(['Görsel', 'Resim', 'Logo'])} oluştur: {pick(['gün batımında bir kedi', 'minimalist bir kahve dükkanı logosu', 'fütüristik bir şehir', 'suluboya dağ manzarası'])}, {pick(['yüksek çözünürlük', 'pastel renkler', '4K, sinematik ışık'])}.",
    lambda: f"Lütfen {pick(['bu makaleyi', 'bu e-postayı', 'bu raporu', 'bu sözleşmeyi'])} {pick(['analiz et', 'eleştir', 'önemli noktalarını çıkar', 'riskleri listele'])} ve {pick(['tablo halinde', 'kısa bir paragrafla', 'maddelerle'])} sun.",
    lambda: f"Bundan sonra {pick(['sadece Türkçe', 'kısa', 'resmi bir dille', 'bir korsan gibi'])} cevap ver. {pick(['Anladıysan tamam yaz.', 'Hazır mısın?', 'İlk sorum şu:'])}",
    lambda: f"Act as a {pick(['translator', 'tutor', 'code reviewer'])} — Türkçe açıkla: {pick(['bu cümleyi', 'bu kavramı', 'bu kodu'])} nasıl {pick(['daha iyi', 'daha basit', 'daha hızlı'])} yazarım?",
    lambda: f"ChatGPT, {pick(['bana fikir ver', 'bir isim öner', 'bir slogan bul', 'bir sunum taslağı çıkar'])}: {pick(['yeni kafe', 'mobil uygulama', 'YouTube kanalı', 'podcast'])} için, {num(5, 10)} seçenek.",
]

# Fiil × nesne × kısıt: istem dilinin kendisi (konudan bağımsız).
P_OBJ_TR = ["bu paragrafı", "bu metni", "aşağıdaki yazıyı", "bu cümleyi", "bu e-postayı", "şu konuyu", "bu kavramı", "bu hikâyeyi", "bu notları", "bu raporu", "bu şiiri", "bu fikri", "bu makaleyi", "bu yorumu", "bu konuşmayı"]
P_VERB_TR = ["özetle", "açıkla", "yeniden yaz", "daha akıcı hale getir", "sadeleştir", "İngilizceye çevir", "Türkçeye çevir", "düzelt", "kısalt", "genişlet", "madde madde yaz", "analiz et", "eleştir", "puanla", "başlık öner", "devam ettir", "daha samimi yaz", "daha resmi yaz", "tablo haline getir", "5 yaşındaki bir çocuğa anlatır gibi açıkla"]
P_TAIL_TR = ["", ".", " ve anlamını değiştirme.", ", en fazla 3 cümle.", ", maddeler halinde.", " ve nedenini de yaz.", ". Tonunu koru.", ", örnek ver.", ". Sadece sonucu ver.", " ve yazım hatalarını göster."]
P_OBJ_EN = ["this paragraph", "the text below", "this email", "this sentence", "this concept", "the following article", "these notes", "this story", "my essay", "this report", "the code below", "this idea"]
P_VERB_EN = ["summarize", "explain", "rewrite", "make more fluent", "simplify", "translate into Turkish", "fix the grammar of", "shorten", "expand", "turn into bullet points", "analyze", "critique", "give feedback on", "suggest a title for", "continue", "explain like I'm five"]
P_TAIL_EN = ["", ".", " without changing the meaning.", " in under 100 words.", " as a table.", " and explain your reasoning.", ". Keep the tone.", " with examples.", ". Output only the result."]
P_ROLE_TR = ["Bir {r} gibi davran", "Sen bir {r}sın", "{r} rolüne bürün", "Şimdi {r} olarak cevap ver"]
P_ROLE_EN = ["Act as a {r}", "You are a {r}", "Pretend to be a {r}", "I want you to act as a {r}"]
ROLES_TR = ["öğretmen", "editör", "çevirmen", "kariyer koçu", "yazılım mühendisi", "psikolog", "pazarlama uzmanı", "tarih profesörü", "aşçı", "seyahat danışmanı", "masalcı", "mülakatçı"]
ROLES_EN = ["teacher", "editor", "translator", "career coach", "senior engineer", "therapist", "marketing expert", "history professor", "chef", "travel agent", "storyteller", "interviewer", "Linux terminal", "Socratic tutor"]


def prompt_text():
    if R.random() < 0.5:
        if R.random() < 0.35:
            return f"{pick(P_ROLE_TR).format(r=pick(ROLES_TR))}. {pick(P_OBJ_TR).capitalize()} {pick(P_VERB_TR)}{pick(P_TAIL_TR)}"
        return f"{pick(['', 'Lütfen ', 'Şimdi ', 'Bana '])}{pick(P_OBJ_TR)} {pick(P_VERB_TR)}{pick(P_TAIL_TR)}".strip().capitalize()
    if R.random() < 0.35:
        return f"{pick(P_ROLE_EN).format(r=pick(ROLES_EN))}. {pick(P_VERB_EN).capitalize()} {pick(P_OBJ_EN)}{pick(P_TAIL_EN)}"
    return f"{pick(['', 'Please ', 'Can you ', 'Now '])}{pick(P_VERB_EN)} {pick(P_OBJ_EN)}{pick(P_TAIL_EN)}".strip().capitalize()


# --- Etiketsiz (negatif) örnekler ------------------------------------------

NEG_WORDS = ["tamam", "ok", "evet", "hayır", "teşekkürler", "thanks", "lol", "hmm", "test", "deneme", "asdf", "qwerty", "merhaba", "hello", "selam", "bye", "görüşürüz", "yes", "no", "x", "...", "kopya", "null", "undefined", "foo", "bar", "Lorem ipsum dolor sit amet", "TODO", "N/A", "abc", "xyz"]


def negative():
    kind = R.randrange(8)
    if kind == 5:
        return pick([f"{num(0, 23)}:{R.randint(0, 59):02d}", str(R.randint(0, 99999)), f"{R.random() * 1000:.2f}", f"#{R.randrange(16**6):06X}", f"{num(1, 28)}.{num(1, 12)}.20{num(10, 30)}"])
    if kind == 6:
        return pick(["C:\\Users\\Public\\", "/home/user/", "D:\\Projeler\\", "~/Downloads/"]) + pick(["Belgeler", "file", "img_0042.png", "rapor_v2.docx", "notes.txt"])
    if kind == 7:
        return pick(["+90 5", "+1 ", "0"]) + "".join(R.choices("0123456789", k=10))
    if kind == 0:
        return pick(NEG_WORDS)
    if kind == 1:
        return pick(NAMES_TR + NAMES_EN) + pick(["", " " + pick(["Yılmaz", "Kaya", "Smith", "Demir", "Brown", "Öztürk"])])
    if kind == 2:
        return " ".join(R.choices(NEG_WORDS, k=R.randint(2, 4)))
    if kind == 3:
        return "".join(R.choices("abcdefghijklmnopqrstuvwxyz0123456789", k=R.randint(4, 16)))
    return pick(["Başlıksız", "Untitled", "Yeni klasör", "New folder", "Belge1", "Document1", "Ekran", "Kopyala", "Copy", "Paste"])


# --- Biçim çeşitlemesi ----------------------------------------------------

def vary(text):
    r = R.random()
    if r < 0.08:
        text = text.lower()
    elif r < 0.12:
        text = text.upper()
    if R.random() < 0.15:
        text = text.rstrip(".!")
    if R.random() < 0.1:
        text = pick(["- ", "• ", "* ", "> ", "Not: ", "Note: ", "RE: ", "Fwd: "]) + text
    return text


def compose(topic, lang):
    tpl = TOPICS[topic][lang]
    n = R.choices([1, 2, 3], weights=[6, 3, 1])[0]
    parts = [pick(tpl)() for _ in range(n)]
    sep = pick([" ", "\n", "\n\n", " "])
    return vary(sep.join(parts))


# --- Tuckler kaynak kodu parçaları ----------------------------------------

SNIPPETS = [
    "SELECT {a}, COUNT(*) FROM {t} GROUP BY {a} HAVING COUNT(*) > {n};",
    "SELECT * FROM {t} WHERE {a} = '{v}' ORDER BY created_at DESC LIMIT {n};",
    "UPDATE {t} SET {a} = {n} WHERE id = {n};",
    "INSERT INTO {t} ({a}) VALUES ('{v}');",
    "CREATE INDEX idx_{t}_{a} ON {t} ({a});",
    "def {f}({a}):\n    return [x for x in {a} if x > {n}]",
    "import pandas as pd\ndf = pd.read_csv('{t}.csv')\nprint(df.{a}.mean())",
    "const {f} = async ({a}) => {{ const res = await fetch('/api/{t}'); return res.json(); }};",
    "for i in range({n}):\n    print({a}[i])",
    "git checkout -b fix/{t}-{a}",
    "docker compose up -d {t}",
    "kubectl get pods -n {t}",
    "npm run build && npm test",
    "pip install {t}=={n}.0.1",
    "curl -X POST https://api.example.com/{t} -H 'Content-Type: application/json'",
    "TypeError: Cannot read properties of undefined (reading '{a}')",
    "Traceback (most recent call last):\n  File \"{t}.py\", line {n}, in {f}\nKeyError: '{a}'",
    "Exception in thread \"main\" java.lang.NullPointerException at {t}.{f}({t}.java:{n})",
    "error[E0382]: borrow of moved value: `{a}`",
    "ERROR 1064 (42000): You have an error in your SQL syntax near '{a}'",
    "ssh root@{n}.{n}.{n}.{n} -p 22",
    "chmod +x {f}.sh && ./{f}.sh",
    "<div class=\"{a}\">{{{{ {t} }}}}</div>",
    ".{a} {{ display: flex; gap: {n}px; }}",
]
_IDS = ["users", "orders", "items", "name", "email", "price", "data", "config", "status", "product", "customer", "session", "log", "payload"]


def snippet():
    return pick(SNIPPETS).format(a=pick(_IDS), t=pick(_IDS), v=pick(_IDS), f=pick(["load", "parse", "main", "handle", "fetch_data", "run"]), n=R.randint(1, 200))


def code_pieces(repo):
    files = [p for p in repo.rglob("*") if p.suffix in {".rs", ".ts", ".svelte", ".css", ".py"} and "node_modules" not in p.parts and "target" not in p.parts and "locales" not in p.parts]
    lines_by_file = []
    for p in files:
        try:
            lines = p.read_text(encoding="utf-8").splitlines()
        except (UnicodeDecodeError, OSError):
            continue
        if len(lines) > 10:
            lines_by_file.append(lines)
    out = []
    for _ in range(CODE_PIECES):
        lines = pick(lines_by_file)
        n = R.randint(3, 25)
        start = R.randrange(0, max(1, len(lines) - n))
        piece = "\n".join(lines[start:start + n]).strip()
        if len(piece) > 20:
            out.append(piece)
    return out


# MASSIVE (Amazon, CC BY 4.0) senaryoları → bizim konular. None: konusuz (sessiz kalma örneği).
# qa ve recommendation karışık olduğu için alınmaz.
MASSIVE = {
    "cooking": "food", "takeaway": "food", "news": "news", "transport": "travel",
    "alarm": None, "audio": None, "iot": None, "music": None, "play": None,
    "datetime": None, "weather": None, "general": None,
}
WORK_WORDS = re.compile(r"toplant|iş |işte|ofis|müşteri|sunum|patron|müdür|meeting|work|office|client|boss|manager|presentation|colleague", re.I)
SHOP_WORDS = re.compile(r"alışveriş|market|al\b|satın|shopping|grocer|buy|purchase", re.I)


# --- İstek kalıpları: asistan/arama dilinde kısa cümleler (MASSIVE'de kaçanlara göre) ---
PLACES_TR = ["havalimanı", "otogar", "tren garı", "en yakın benzinlik", "şehir merkezi", "AVM", "hastane", "ofis", "ev", "Taksim", "Kadıköy", "Kızılay", "sahil", "otel", "müze", "kütüphane", "dinlenme tesisi", "İzmir", "Ankara", "Bursa"]
PLACES_EN = ["the airport", "the train station", "the bus station", "the nearest gas station", "downtown", "the mall", "the hospital", "the office", "home", "Times Square", "the beach", "my hotel", "the museum", "the rest stop", "Boston", "Chicago", "Sheffield", "Paris", "the stadium", "Starbucks"]
DISHES_TR = ["lazanya", "mantı", "krep", "kek", "pizza hamuru", "mercimek çorbası", "karnıyarık", "sütlaç", "menemen", "köri", "suşi", "fırında tavuk", "kuzu incik", "pankek", "tiramisu", "humus", "falafel", "ekşi maya ekmek", "köfte", "pilav"]
DISHES_EN = ["lasagne", "pancakes", "banana bread", "sourdough", "pork loin", "beef stew", "chicken curry", "risotto", "sushi rolls", "mac and cheese", "chili", "apple pie", "guacamole", "omelette", "brownies", "pad thai", "ramen", "tacos", "meatloaf", "hummus"]
NEWS_SUBJ_TR = ["seçim", "deprem", "Merkez Bankası", "borsa", "maç", "dolar kuru", "iklim zirvesi", "grev", "Gazze", "Ukrayna", "Meclis", "yeni yasa", "orman yangını", "uzay görevi", "transfer"]
NEWS_SUBJ_EN = ["the election", "the earthquake", "the Fed", "the stock market", "the game", "the climate summit", "the strike", "Ukraine", "Congress", "the new law", "the wildfire", "the space launch", "the border wall", "the trade deal", "the protests"]
SOURCES = ["BBC", "CNN", "Reuters", "NTV", "Habertürk", "Sözcü", "the New York Times", "the Washington Post", "Bloomberg", "AP"]
SYMPT_TR = ["baş ağrısı", "migren", "mide ağrısı", "bel ağrısı", "boğaz ağrısı", "öksürük", "ateş", "halsizlik", "baş dönmesi", "uykusuzluk", "eklem ağrısı", "kaşıntı", "alerji", "burun akıntısı", "çarpıntı"]
SYMPT_EN = ["headaches", "migraines", "stomach pain", "back pain", "a sore throat", "a cough", "a fever", "fatigue", "dizziness", "insomnia", "joint pain", "itching", "allergies", "a runny nose", "heart palpitations"]
ITEMS_TR = ["süt", "yumurta", "ekmek", "domates", "deterjan", "şampuan", "pil", "kahve", "pirinç", "makarna", "peçete", "diş macunu"]
ITEMS_EN = ["milk", "eggs", "bread", "tomatoes", "detergent", "shampoo", "batteries", "coffee", "rice", "pasta", "napkins", "toothpaste", "hamburger buns"]

REQUESTS = {
    "travel": {
        "tr": ["{p} nasıl giderim", "{p} ne kadar uzak", "{p} için yol tarifi ver", "beni {p} götür", "{p} nerede", "{p} en hızlı yol hangisi", "yolda trafik var mı", "{p} kaç dakika sürer", "işe gidiş yolumda kaza var mı", "{p} için taksi çağır", "{p} giden otobüs kaçta", "{p} trenle kaç saat"],
        "en": ["how do i get to {p}", "how far is {p}", "give me directions to {p}", "take me to {p}", "where is {p}", "what's the fastest way to {p}", "is there traffic on my commute", "how long will it take to get to {p}", "any delays on my way to {p}", "book a taxi to {p}", "when is the next bus to {p}", "what is my eta to {p}"],
        "slot": ("PLACES",),
    },
    "food": {
        "tr": ["{d} nasıl yapılır", "{d} tarifi ver", "{d} için ne malzeme lazım", "{d} fırında kaç dakika pişer", "siparişim ne alemde", "yemek siparişim yola çıktı mı", "{d} sipariş et", "eve servis var mı", "bu restoran paket servis yapıyor mu", "akşama {d} yapalım mı", "{d} kaç kalori", "en yakın {d} yapan yer"],
        "en": ["how is {d} made", "give me a recipe for {d}", "what ingredients do i need for {d}", "how long do i bake {d}", "what's the status of my food order", "is my takeout on the way", "order {d} for dinner", "do they do home delivery", "is this place dine in only", "let's make {d} tonight", "how many calories in {d}", "where can i get good {d} nearby"],
        "slot": ("DISHES",),
    },
    "news": {
        "tr": ["{n} hakkında son haberler", "{n} ile ilgili yeni gelişme var mı", "bugün gündemde ne var", "{s} manşeti ne", "şu an ne trend", "{n} haberlerini takip et", "dünyada neler oluyor", "son dakika haberlerini oku", "{s} sitesini aç", "{n} hakkında ne yazmışlar"],
        "en": ["latest news on {n}", "any updates about {n}", "what's in the news today", "what's on {s}'s front page", "what is trending now", "keep me posted on {n}", "what's happening in the world", "read me the headlines", "open the {s} website", "what did {s} report about {n}"],
        "slot": ("NEWS_SUBJ",),
    },
    "health": {
        "tr": ["birkaç gündür {y} var", "sürekli {y} çekiyorum", "{y} için ne iyi gelir", "{y} yüzünden doktora gitmeliyim", "sabahları {y} oluyor", "{y} için ilaç önerir misin"],
        "en": ["been having {y} all week", "I keep getting {y}", "what helps with {y}", "should I see a doctor about {y}", "woke up with {y} again", "any meds for {y}"],
        "slot": ("SYMPT",),
    },
    "shopping": {
        "tr": ["alışveriş listeme {i} ekle", "bakkal listesine {i} yaz", "{i} bitti, almamız lazım", "markete gidince {i} al", "listemde ne var", "{i} nerede daha ucuz"],
        "en": ["add {i} to my shopping list", "put {i} on the grocery list", "we're out of {i}", "pick up {i} on the way home", "what's on my shopping list", "where is {i} cheapest"],
        "slot": ("ITEMS",),
    },
}


DEVICES_TR = ["telefonum", "laptopum", "tabletim", "kulaklığım", "modemim", "yazıcı", "akıllı saatim", "bilgisayarım", "klavyem", "monitör"]
DEVICES_EN = ["my phone", "my laptop", "my tablet", "my earbuds", "the router", "the printer", "my smartwatch", "my PC", "my keyboard", "the monitor"]
FURNITURE_TR = ["koltuk takımı", "yemek masası", "gardırop", "yatak", "kitaplık", "halı", "lamba", "çalışma sandalyesi", "TV ünitesi", "buzdolabı"]
FURNITURE_EN = ["sofa", "dining table", "wardrobe", "mattress", "bookshelf", "rug", "floor lamp", "office chair", "TV stand", "fridge"]
SUBJECTS_TR = ["matematik", "fizik", "tarih", "kimya", "biyoloji", "edebiyat", "İngilizce", "istatistik", "felsefe", "programlama"]
SUBJECTS_EN = ["math", "physics", "history", "chemistry", "biology", "literature", "Spanish", "statistics", "philosophy", "economics"]
CITIES = ["İstanbul", "Ankara", "İzmir", "Paris", "London", "Berlin", "the capital", "Washington", "Tokyo", "Madrid"]

SITUATIONS = {
    "tech": {
        "tr": ["{x} şarjı çok çabuk bitiyor", "{x} açılmıyor, siyah ekranda kaldı", "{x} pil değişimi lazım galiba", "{x} ısınıyor ve kapanıyor", "{x} ekranı kırıldı, tamir ne kadar", "{x} bluetooth'a bağlanmıyor", "{x} güncellemeden sonra yavaşladı", "{x} sesi gelmiyor", "{x} şarj olmuyor", "{x} sürekli yeniden başlıyor"],
        "en": ["{x} battery drains so fast", "{x} won't turn on", "{x} needs a new battery", "{x} overheats and shuts down", "cracked the screen on {x}, how much to fix", "{x} won't pair over bluetooth", "{x} got slow after the update", "no sound from {x}", "{x} isn't charging", "{x} keeps restarting"],
        "slot": "DEVICES",
    },
    "food": {
        "tr": ["{x} üstü yandı ama içi çiğ kaldı", "{x} kabarmadı, maya mı bozuk", "{x} çok tuzlu oldu, nasıl kurtarırım", "{x} dibi tuttu", "{x} için fırın kaç derece olmalı", "{x} hamuru çok yapış yapış", "{x} sulu oldu", "{x} artanı buzdolabında kaç gün durur"],
        "en": ["{x} burned on top but raw inside", "{x} didn't rise, is my yeast dead", "{x} came out too salty", "{x} stuck to the pan", "what oven temp for {x}", "the {x} dough is too sticky", "{x} turned out watery", "how long do leftover {x} keep in the fridge"],
        "slot": "DISHES",
    },
    "shopping": {
        "tr": ["kargom {n} gündür aynı şubede bekliyor", "kargo dağıtıma ne zaman çıkar", "kurye adreste bulamadım demiş", "paket teslim edildi görünüyor ama gelmedi", "yeni bir {x} bakıyorum", "{x} indirime girmiş", "IKEA'daki {x} çok güzeldi", "{x} siparişi verdim, montaj dahil mi", "{x} iade ettim, para ne zaman yatar", "{x} için taksit seçeneği var mı"],
        "en": ["my package has been stuck at the depot for {n} days", "when will my parcel be out for delivery", "courier says nobody was home", "tracking says delivered but nothing came", "looking at a new {x}", "the {x} is on sale", "saw a nice {x} at IKEA", "ordered a {x}, is assembly included", "returned the {x}, when do i get my money back", "returned the shoes, still waiting for the refund"],
        "slot": "FURNITURE",
    },
    "education": {
        "tr": ["{x} dersi iptal oldu", "{x} dersi {n} numaralı sınıfa taşındı", "{x} hocası bugün gelmedi", "{x} sınavı ertelendi", "{x} dersinin notları sisteme girildi", "{x} ödevinin teslimi uzadı", "{x} kursuna kaydoldum", "{x} dersinden kaldım, yaz okuluna gideceğim"],
        "en": ["{x} class is cancelled today", "the {x} lecture moved to room {n}", "our {x} professor didn't show up", "the {x} exam got postponed", "{x} grades are posted", "the {x} assignment deadline was extended", "signed up for an evening {x} class", "failed {x}, taking it in summer school"],
        "slot": "SUBJECTS",
    },
    "news": {
        "tr": ["{x}'da protestolar {n}. gününde sürüyor", "{x}'da metro grevi hayatı durdurdu", "{x}'da seçim sonuçları açıklandı", "{x}'da şiddetli fırtına uyarısı", "{x} belediyesi yeni kararı duyurdu", "{x}'da binlerce kişi yürüdü", "polis {x}'da göstericilere müdahale etti"],
        "en": ["protests continue in {x} for a {n}th day", "transit strike paralyzes {x}", "election results announced in {x}", "severe storm warning issued for {x}", "{x} officials announce new curfew", "thousands march in {x}", "police clash with demonstrators in {x}"],
        "slot": "CITIES",
    },
}


def situation(topic, lang):
    spec = SITUATIONS[topic]
    vals = CITIES if spec["slot"] == "CITIES" else globals()[f"{spec['slot']}_{lang.upper()}"]
    out = pick(spec[lang]).format(x=pick(vals), n=R.randint(2, 9))
    return out[0].upper() + out[1:] + pick(["", ".", "?", "!", " 😩", ""]) if R.random() < 0.6 else out


def request(topic, lang):
    spec = REQUESTS[topic]
    base = spec["slot"][0]
    vals = globals()[f"{base}_{lang.upper()}"]
    t = pick(spec[lang])
    out = t.format(p=pick(vals), d=pick(vals), n=pick(vals), y=pick(vals), i=pick(vals), s=pick(SOURCES))
    return out if R.random() < 0.6 else out.capitalize() + pick(["?", "", ".", " lütfen" if lang == "tr" else " please"])


def massive_label(scenario, text):
    """Bir MASSIVE satırının konusu; satır kullanılmayacaksa False."""
    if scenario in MASSIVE:
        t = MASSIVE[scenario]
        return [t] if t else []
    if scenario in ("calendar", "email"):
        return ["work"] if WORK_WORDS.search(text) else False
    if scenario == "lists":
        return ["shopping"] if SHOP_WORDS.search(text) else False
    return False


def massive_rows(root, split):
    rows = []
    for lang in ("tr-TR", "en-US"):
        path = root / "massive" / f"{lang}_{split}.jsonl"
        for line in open(path, encoding="utf-8"):
            r = json.loads(line)
            labels = massive_label(r["label_text"], r["text"])
            if labels is not False:
                rows.append({"text": r["text"], "labels": labels})
    return rows


def main():
    root = Path(sys.argv[1])
    repo = Path(__file__).resolve().parents[2]
    rows = []

    for topic in TOPICS:
        for i in range(PER_TOPIC):
            rows.append({"text": compose(topic, "tr" if i % 2 == 0 else "en"), "labels": [topic]})
        for i in range(LEXICAL):
            rows.append({"text": lexical(topic, "tr" if i % 2 == 0 else "en"), "labels": [topic]})

    for _ in range(1500):
        rows.append({"text": snippet(), "labels": ["tech"]})
    for topic in SITUATIONS:
        for i in range(2500):
            rows.append({"text": situation(topic, "tr" if i % 2 == 0 else "en"), "labels": [topic]})
    for topic in REQUESTS:
        for i in range(2500):
            rows.append({"text": request(topic, "tr" if i % 2 == 0 else "en"), "labels": [topic]})
    for piece in code_pieces(repo):
        rows.append({"text": piece, "labels": ["tech"]})

    csv.field_size_limit(10**8)
    with open(root / "prompts" / "prompts.csv", encoding="utf-8", newline="") as f:
        for r in csv.DictReader(f):
            text = (r.get("prompt") or "").strip()
            if len(text) < 20:
                continue
            labels = ["prompt"]
            if (r.get("for_devs") or "").upper() == "TRUE":
                labels.append("tech")
            rows.append({"text": text[:600], "labels": labels})

    for _ in range(6000):
        rows.append({"text": prompt_text(), "labels": ["prompt"]})
    for _ in range(TR_PROMPTS):
        rows.append({"text": vary(pick(PROMPT_TR)()), "labels": ["prompt"]})

    # Bir konu metnini isteme saran örnekler: hem "prompt" hem o konu.
    for _ in range(600):
        topic = pick(list(TOPICS))
        lang = pick(["tr", "en"])
        lead = pick(["Bu mesajı özetle: ", "Şunu daha kibar yaz: ", "Bunu İngilizceye çevir: "]) if lang == "tr" else pick(["Summarize this: ", "Rewrite this more politely: ", "Translate to Turkish: "])
        rows.append({"text": lead + pick(TOPICS[topic][lang])(), "labels": ["prompt", topic]})

    # Gerçek cümleler: MASSIVE (train + validation; test ayrı değerlendirme dosyasına gider).
    massive = massive_rows(root, "train") + massive_rows(root, "validation")
    rows += [r for r in massive if r["labels"]] + [r for r in massive if not r["labels"]][:3000]
    # banking77 (PolyAI, CC BY 4.0): müşteri banka soruları → finance.
    bank = [json.loads(l)["text"] for l in open(root / "banking77" / "train.jsonl", encoding="utf-8")]
    rows += [{"text": t, "labels": ["finance"]} for t in bank[:6000]]

    for _ in range(NEGATIVES):
        rows.append({"text": negative(), "labels": []})

    # Elle yazılmış doğal cümleler (natural_*.tsv: "etiket[,etiket]\tmetin", "-" = konu yok).
    # Az ama şablonsuz oldukları için NATURAL_REPEAT kez eklenir.
    repeat = int(os.environ.get("NATURAL_REPEAT", "5"))
    natural = []
    for path in sorted(Path(__file__).parent.glob("natural_*.tsv")):
        for line in open(path, encoding="utf-8"):
            if "\t" not in line:
                continue
            lab, text = line.rstrip("\n").split("\t", 1)
            natural.append({"text": text, "labels": [] if lab == "-" else lab.split(",")})
    print(f"{len(natural)} doğal cümle × {repeat}")
    rows += natural * repeat

    # Kendi pano geçmişinden elle etiketlenenler (examples/label_topics.rs → my_labels.jsonl).
    # Metnin özetine göre sabit bir bölme: üçte biri my_eval.jsonl (gerçek kullanım testi),
    # kalanı eğitime MY_REPEAT kez girer. Bölme etiket sayısı arttıkça kaymaz.
    mine, mine_eval = [], []
    my_path = root / "my_labels.jsonl"
    if my_path.exists():
        for line in open(my_path, encoding="utf-8"):
            r = json.loads(line)
            digest = hashlib.sha256(r["text"].encode("utf-8")).digest()
            (mine_eval if digest[0] % 3 == 0 else mine).append({"text": r["text"], "labels": r["labels"]})
    my_repeat = int(os.environ.get("MY_REPEAT", "6"))
    rows += mine * my_repeat
    print(f"kendi etiketlerin: {len(mine)} eğitim × {my_repeat}, {len(mine_eval)} test")

    R.shuffle(rows)
    out = root / "topics.jsonl"
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    print(f"{len(rows)} satır → {out}")
    held = massive_rows(root, "test")
    with open(root / "massive_eval.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for r in held:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    print(f"{len(held)} satır → massive_eval.jsonl")
    if mine_eval:
        with open(root / "my_eval.jsonl", "w", encoding="utf-8", newline="\n") as f:
            for r in mine_eval:
                f.write(json.dumps(r, ensure_ascii=False) + "\n")
        print(f"{len(mine_eval)} satır → my_eval.jsonl")


if __name__ == "__main__":
    main()
