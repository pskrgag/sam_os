use crate::bindings_NameServer::NameServer;
use alloc::vec::Vec;
use bindings_Nic::Nic as NicBindings;
use net::ethernet::Mac;
use rtl::error::ErrorType;

pub struct Nic {
    receive: NicBindings,
    transmit: NicBindings,
}

impl Nic {
    pub async fn new(ns: &NameServer) -> Result<Self, ErrorType> {
        let nic = ns.Get("nic".try_into().unwrap()).await.unwrap();

        let receive = NicBindings::new(nic.handle).await?;
        let transmit = receive.try_clone().await?;

        Ok(Self { receive, transmit })
    }

    pub async fn read_packet(&self) -> Result<Vec<u8>, ErrorType> {
        let res = self.receive.Receive().await?;

        Ok(res.data)
    }

    pub async fn send_packet(&self, data: &[u8]) -> Result<(), ErrorType> {
        self.transmit.Send(data.to_vec()).await?;

        Ok(())
    }

    pub async fn mac(&self) -> Result<Mac, ErrorType> {
        let res = self.transmit.Mac().await?;

        Mac::try_from(res.mac)
    }
}

include!(concat!(env!("OUT_DIR"), "/nic.rs"));
