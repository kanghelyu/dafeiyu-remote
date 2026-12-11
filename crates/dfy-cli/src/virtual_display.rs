// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// Copyright (c) 2026 Dafeiyu Remote contributors

use anyhow::{bail, Context, Result};
use dfy_vdisplay::{
    capability, create_backend, VirtualDisplayBackend, VirtualDisplayInfo, VirtualDisplaySpec,
};

const MAX_AGENT_DISPLAYS: u32 = 16;

pub struct ManagedVirtualDisplays {
    backend: Box<dyn VirtualDisplayBackend>,
    ids: Vec<u32>,
    /// How many of `ids` were already attached before this process started
    /// (leftovers from a forced exit that were adopted instead of duplicated).
    #[cfg(windows)]
    reused: u32,
    selected: u32,
}

impl ManagedVirtualDisplays {
    pub fn create(count: u32, selected: u32, spec: &VirtualDisplaySpec) -> Result<Self> {
        if !(1..=MAX_AGENT_DISPLAYS).contains(&count) {
            bail!("虚拟显示数量必须在 1..={MAX_AGENT_DISPLAYS}（收到 {count}）");
        }
        if selected >= count {
            bail!("虚拟显示器索引 {selected} 超出范围（共 {count} 个）");
        }
        spec.validate()?;
        let backend = create_backend().context("创建虚拟显示后端失败")?;
        if !backend.is_available() {
            bail!(
                "当前平台虚拟显示后端不可用：{}",
                dfy_vdisplay::platform_name()
            );
        }
        if count > 1 && backend.capabilities() & capability::MULTI_MONITOR == 0 {
            bail!("当前虚拟显示后端不支持多个独立显示器");
        }
        // 上一次进程被强制结束（没有走 Drop）时，已经创建的扩展屏会继续挂在桌面上。
        // 直接复用它们而不是再叠加第二块“额外的屏幕”：系统保留上次的排列与分辨率，
        // 用户看到的仍是同一块扩展屏；退出时仍由本 lease 负责清理。
        //
        // 注意：名称提示只保存在创建它的进程内（`WinDriverBackend` 的 connection.names），
        // 被强制结束后再启动时 list() 拿到的 name_hint 是空的，所以空名称必须视为遗留屏；
        // 本后端的列表只包含我们自己驱动的虚拟屏，因此按“已连接”直接接管是安全的。
        let prefix = if spec.name_hint.is_empty() {
            "dfy-virtual".to_string()
        } else {
            spec.name_hint.clone()
        };
        let adopted: Vec<VirtualDisplayInfo> = backend
            .list()
            .unwrap_or_default()
            .into_iter()
            .filter(|display| display.attached)
            .filter(|display| {
                let name = display.spec.name_hint.as_str();
                name.is_empty() || name.starts_with(&prefix)
            })
            .take(count as usize)
            .collect();
        let mut ids: Vec<u32> = adopted.iter().map(|display| display.id).collect();
        if !ids.is_empty() {
            tracing::info!(
                displays = ?ids,
                "复用上次遗留的虚拟显示（异常退出后留下的扩展屏），不再叠加新屏"
            );
            // 让遗留屏回到本次请求的分辨率/刷新率/DPI，保证串流画面与采集端点一致。
            for (index, display) in adopted.iter().enumerate() {
                let mut wanted = spec.clone();
                if wanted.name_hint.is_empty() {
                    wanted.name_hint = format!("dfy-virtual-{}", index + 1);
                } else {
                    wanted.name_hint = format!("{}-{}", wanted.name_hint, index + 1);
                }
                wanted.validate()?;
                if display.spec.width != wanted.width
                    || display.spec.height != wanted.height
                    || display.spec.refresh_hz != wanted.refresh_hz
                    || display.spec.dpi != wanted.dpi
                {
                    backend.update(display.id, &wanted).with_context(|| {
                        format!(
                            "把遗留虚拟显示 {} 调整为 {}x{} 失败",
                            display.id, wanted.width, wanted.height
                        )
                    })?;
                }
            }
        }
        let first_new = ids.len() as u32;
        for index in first_new..count {
            let mut current = spec.clone();
            if current.name_hint.is_empty() {
                current.name_hint = format!("dfy-virtual-{}", index + 1);
            } else {
                current.name_hint = format!("{}-{}", current.name_hint, index + 1);
            }
            current.validate()?;
            ids.push(backend.create(&current).with_context(|| {
                format!(
                    "创建第 {} 个虚拟显示失败（{}x{}）",
                    index + 1,
                    current.width,
                    current.height
                )
            })?);
        }
        #[cfg(windows)]
        let reused = first_new;
        let selected = ids[selected as usize];
        Ok(Self {
            backend,
            ids,
            #[cfg(windows)]
            reused,
            selected,
        })
    }

    pub fn ids(&self) -> &[u32] {
        &self.ids
    }

    pub fn selected_id(&self) -> u32 {
        self.selected
    }

    /// Number of displays adopted from a previous (crashed) agent process.
    /// 只有 Windows 在把虚拟屏匹配到 DXGI 输出时才需要这份诊断信息。
    #[cfg(windows)]
    pub fn reused_count(&self) -> u32 {
        self.reused
    }

    /// Index of the selected display inside [`Self::ids`].
    #[cfg(windows)]
    pub fn selected_index(&self) -> usize {
        self.ids
            .iter()
            .position(|id| *id == self.selected)
            .unwrap_or(0)
    }

    pub fn refresh(&self) -> Result<VirtualDisplayInfo> {
        let displays = self.backend.list()?;
        let selected = displays
            .into_iter()
            .find(|display| display.id == self.selected)
            .with_context(|| format!("虚拟显示 {} 已从注册表消失", self.selected))?;
        if !selected.attached {
            bail!("虚拟显示 {} 当前未连接", self.selected);
        }
        Ok(selected)
    }

    pub fn capture_endpoint(&self) -> Result<Option<String>> {
        self.refresh()?;
        self.backend
            .capture_endpoint(self.selected)
            .context("查询虚拟显示采集端点失败")
    }
}

impl Drop for ManagedVirtualDisplays {
    fn drop(&mut self) {
        for id in self.ids.iter().rev() {
            if let Err(err) = self.backend.destroy(*id) {
                tracing::warn!(display = *id, error = %err, "清理虚拟显示失败");
            }
        }
    }
}

pub fn list() -> Result<Vec<VirtualDisplayInfo>> {
    create_backend()?.list()
}

pub fn update(id: u32, spec: &VirtualDisplaySpec) -> Result<()> {
    create_backend()?.update(id, spec)
}

pub fn destroy(id: u32) -> Result<()> {
    create_backend()?.destroy(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_counts_before_touching_the_backend() {
        let spec = VirtualDisplaySpec::hd_1080p();
        assert!(ManagedVirtualDisplays::create(0, 0, &spec).is_err());
        assert!(ManagedVirtualDisplays::create(17, 0, &spec).is_err());
        assert!(ManagedVirtualDisplays::create(2, 2, &spec).is_err());
    }
}
