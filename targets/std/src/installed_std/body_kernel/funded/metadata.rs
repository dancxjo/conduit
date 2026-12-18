use super::*;
use conduit_plan_lowering::fragment_set::FragmentSetLayout;

pub(super) fn metadata(
    bytes: &mut usize,
    layout: &FragmentSetLayout,
    parts: usize,
) -> Result<(), String> {
    let nodes = usize::from(layout.nodes);
    add(bytes, array::<Option<String>>(MAX_NODES)?)?;
    add(
        bytes,
        array::<Option<super::super::super::chat_state_back::ChatStateHost>>(nodes)?,
    )?;
    add(
        bytes,
        array::<Option<super::super::super::typed_record_back::TypedRecordHost>>(nodes)?,
    )?;
    add(
        bytes,
        array::<Option<super::super::super::image_text_back::ImageTextHost>>(nodes)?,
    )?;
    add(
        bytes,
        array::<Option<super::super::super::image_text_record_back::ImageTextRecordHost>>(nodes)?,
    )?;
    add(
        bytes,
        array::<Option<super::super::super::text_state_back::TextStateHost>>(nodes)?,
    )?;
    add(
        bytes,
        array::<super::super::super::data_text_host::DataTextGenerationHosts<'_>>(parts)?,
    )?;
    add(
        bytes,
        "value/text"
            .len()
            .checked_mul(parts)
            .ok_or("Tick data metadata overflow")?,
    )?;
    add(bytes, array::<LoweredFragmentActivations>(parts)?)?;
    // Fragment/Plan reference lists plus one table binding reference list.
    add(bytes, array::<&conduit_core::PlanFragment>(parts)?)?;
    add(bytes, array::<&conduit_core::Plan>(parts)?)?;
    add(
        bytes,
        array::<&conduit_plan_lowering::lowering::LoweredPlanFragment>(parts)?,
    )?;
    Ok(())
}
