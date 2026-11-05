//! Tarjeta real por PC/SC.

use td_domain::{DomainError, Result};

use crate::apdu::CardTransport;

pub struct PcscCard {
    card: pcsc::Card,
    atr: Vec<u8>,
}

impl PcscCard {
    /// Primer lector disponible, en modo **exclusivo**: en macOS el sistema
    /// sondea lectores (identidades PIV/CAC) y un APDU intercalado entre
    /// VERIFY PIN y MSE SET invalida la autenticación ("MSE SET falló: 6F00").
    pub fn open_first() -> Result<Self> {
        let no_reader = || DomainError::unavailable("No se detectó ningún lector de tarjetas");
        let ctx = pcsc::Context::establish(pcsc::Scope::User).map_err(|_| no_reader())?;
        let readers = ctx.list_readers_owned().map_err(|_| no_reader())?;
        let reader = readers.first().ok_or_else(no_reader)?;
        let card = ctx
            .connect(reader, pcsc::ShareMode::Exclusive, pcsc::Protocols::ANY)
            .map_err(|e| {
                DomainError::unavailable(format!("Error conectando con la tarjeta: {e}"))
            })?;
        let atr = card
            .get_attribute_owned(pcsc::Attribute::AtrString)
            .map_err(|e| {
                DomainError::unavailable(format!("Error conectando con la tarjeta: {e}"))
            })?;
        Ok(Self { card, atr })
    }

    fn raw(&self, apdu: &[u8]) -> Result<(Vec<u8>, u16)> {
        let mut buf = [0u8; pcsc::MAX_BUFFER_SIZE_EXTENDED];
        let resp = self.card.transmit(apdu, &mut buf).map_err(|e| {
            DomainError::internal(format!("Error de comunicación con la tarjeta: {e}"))
        })?;
        if resp.len() < 2 {
            return Err(DomainError::internal("Respuesta APDU sin status word"));
        }
        let (data, sw) = resp.split_at(resp.len() - 2);
        Ok((data.to_vec(), u16::from_be_bytes([sw[0], sw[1]])))
    }
}

impl CardTransport for PcscCard {
    fn atr(&self) -> Vec<u8> {
        self.atr.clone()
    }

    /// Resuelve `61xx` (GET RESPONSE) y `6Cxx` (reenviar con Le correcto).
    fn transmit(&mut self, apdu: &[u8]) -> Result<(Vec<u8>, u16)> {
        let (mut data, mut sw) = self.raw(apdu)?;
        if sw >> 8 == 0x6c && apdu.len() >= 5 {
            let mut retry = apdu.to_vec();
            *retry.last_mut().unwrap() = sw as u8;
            (data, sw) = self.raw(&retry)?;
        }
        while sw >> 8 == 0x61 {
            let (more, next) = self.raw(&[0x00, 0xc0, 0x00, 0x00, sw as u8])?;
            data.extend(more);
            sw = next;
        }
        Ok((data, sw))
    }
}
